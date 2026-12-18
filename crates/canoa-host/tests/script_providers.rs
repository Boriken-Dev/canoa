//! Providers written with the Canoa SDK in Python and in JavaScript, loaded by the host from the examples under `examples/providers`
//! through Guatiao's sources: an `agent_vendor` the host lists as an agent, a `store_extension` that adds a Store type, one
//! library that serves a `profile_item`, a `settings_section`, a `panel_tab` and `catalog_generator`s the host lists and reads, and a
//! `usage_reader` the host reads an agent's quota through, and an extension that contributes a variable and keeps a daemon. Each
//! language builds its source from Cargo's checkout of Guatiao at the workspace's revision: Python against the interpreter
//! `CANOA_TEST_PYTHON` names (a Python 3.9 or later with its shared library), JavaScript with a C compiler for QuickJS
//! (`CANOA_TEST_JS` set to anything). Without a variable its test is ignored, and a run counts it as not run.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "tests name what they use from std"
)]

#[cfg(not(canoa_test_python))]
#[test]
#[ignore = "NOT RUN: set CANOA_TEST_PYTHON to a Python 3.9 or later that has its shared library"]
fn python_providers_need_a_python() {
    panic!("CANOA_TEST_PYTHON names no Python");
}

#[cfg(not(canoa_test_js))]
#[test]
#[ignore = "NOT RUN: set CANOA_TEST_JS to anything, with a C compiler on the machine, to build the QuickJS source"]
fn javascript_providers_need_a_compiler() {
    panic!("CANOA_TEST_JS is not set");
}

/// Held while a test has a host in this process: a host installs the process's network routes when it starts, so two at once leave each
/// other's accounts on whichever routes the last to start named.
#[cfg(any(canoa_test_python, canoa_test_js))]
fn one_host_at_a_time() -> std::sync::MutexGuard<'static, ()> {
    static HOSTED: std::sync::Mutex<()> = std::sync::Mutex::new(());
    HOSTED
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

#[cfg(any(canoa_test_python, canoa_test_js))]
mod linked;
#[cfg(canoa_test_js)]
#[path = "script_providers/overlay_extension.rs"]
mod overlay_extension;
#[cfg(any(canoa_test_python, canoa_test_js))]
mod support;

#[cfg(any(canoa_test_python, canoa_test_js))]
#[allow(dead_code)]
mod with_source {
    use std::path::{Path, PathBuf};
    use std::process::Command;

    use serde_json::{Value, json};

    use crate::linked::{Hosted, ask, open_session};
    use crate::support::{example, quoted};

    /// The root of the Cargo checkout of the package `name`, where its workspace is.
    pub fn checkout(name: &str) -> PathBuf {
        let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
        let manifest = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../Cargo.toml");
        let output = Command::new(cargo)
            .args(["metadata", "--format-version", "1", "--manifest-path"])
            .arg(&manifest)
            .output()
            .expect("cargo metadata runs");
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let metadata: Value = serde_json::from_slice(&output.stdout).expect("JSON");
        let package = metadata["packages"]
            .as_array()
            .expect("packages")
            .iter()
            .find(|package| package["name"] == name)
            .unwrap_or_else(|| panic!("{name} is in the graph"));
        // <checkout>/crates/<name>/Cargo.toml
        PathBuf::from(package["manifest_path"].as_str().expect("a path"))
            .ancestors()
            .nth(3)
            .expect("a crate under <checkout>/crates")
            .to_path_buf()
    }

    pub fn copy_tree(from: &Path, to: &Path) {
        std::fs::create_dir_all(to).expect("a directory");
        for entry in std::fs::read_dir(from).expect("a readable checkout") {
            let entry = entry.expect("a readable entry");
            let target = to.join(entry.file_name());
            if entry.file_type().expect("a file type").is_dir() {
                copy_tree(&entry.path(), &target);
            } else {
                std::fs::copy(entry.path(), &target).expect("a file copies");
            }
        }
    }

    /// Builds the source crate `krate` of Guatiao from a copy of its checkout, since a build writes beside its manifest. The
    /// copy is named after the checkout's directory, which Cargo names by revision, and shared by every test of the run.
    pub fn build_source(krate: &str, library: &str, environment: &[(&str, String)]) -> PathBuf {
        // Tests of one run build and copy the same tree: one at a time.
        static BUILDING: std::sync::Mutex<()> = std::sync::Mutex::new(());
        let _one_at_a_time = BUILDING
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let guatiao = checkout("guatiao");
        let revision = guatiao
            .file_name()
            .expect("Cargo's checkout is a directory of its own");
        let scratch = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
            .join(krate)
            .join(revision);
        let copy = scratch.join("guatiao");
        if !copy.join("Cargo.toml").is_file() {
            copy_tree(&guatiao.join("crates"), &copy.join("crates"));
            // The source's tests name the example kinds of Guatiao by path.
            copy_tree(&guatiao.join("examples"), &copy.join("examples"));
            std::fs::copy(guatiao.join("Cargo.toml"), copy.join("Cargo.toml")).expect("copied");
        }
        // The copy has no lock of its own: the workspace's gives it the versions the machine already holds, and the build
        // reads only them. The test process's environment names no home of the person's, so Cargo's own is named here; a build
        // that reached the registry would dial out.
        if !copy.join("Cargo.lock").is_file() {
            std::fs::copy(repository().join("Cargo.lock"), copy.join("Cargo.lock"))
                .expect("the workspace's lock is copied");
        }
        let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
        let mut command = Command::new(cargo);
        if std::env::var_os("CARGO_HOME").is_none()
            && let Some(home) = crate::support::isolation::real_home()
        {
            command.env("CARGO_HOME", home.join(".cargo"));
        }
        command
            .arg("build")
            .arg("--offline")
            .arg("--manifest-path")
            .arg(copy.join(format!("crates/{krate}/Cargo.toml")))
            .arg("--target-dir")
            .arg(scratch.join("target"));
        for (name, value) in environment {
            command.env(name, value);
        }
        let built = command.output().expect("cargo runs");
        assert!(
            built.status.success(),
            "the {krate} source did not build:\n{}",
            String::from_utf8_lossy(&built.stderr)
        );
        scratch.join("target/debug").join(format!(
            "{}{library}{}",
            std::env::consts::DLL_PREFIX,
            std::env::consts::DLL_SUFFIX
        ))
    }

    /// The SDK's folder for a language, and the folder of an example's library by its kind.
    pub fn repository() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
    }

    pub fn list(paths: &[PathBuf]) -> String {
        let quoted: Vec<String> = paths
            .iter()
            .map(|path| quoted(&path.to_string_lossy()))
            .collect();
        format!("[{}]", quoted.join(", "))
    }

    /// canoa.cfg with one store extension entry, whose source also holds the vendor example's library: the host lists a source's
    /// agents from every origin it loads, so one entry shows both kinds.
    pub fn config(source: &Path, provider: &str, settings: &str) -> String {
        // The host serves at least one entry; this agent is the one other tests use.
        let agent = example("stdio_agent", false);
        let listing = repository().join("examples/providers/team_skills.json");
        // A program that prints the listing, on each platform's own tool.
        #[cfg(windows)]
        let echo = format!(
            "[\"cmd\", \"/C\", \"type\", {}]",
            // `type` reads a `/` as the start of an option.
            quoted(&listing.to_string_lossy().replace('/', "\\"))
        );
        #[cfg(not(windows))]
        let echo = format!("[\"cat\", {}]", quoted(&listing.to_string_lossy()));
        format!(
            "[host.agents.Probe]\nprogram = {}\nargs = [\"--scripted\"]\n\n\
             [host.extensions.examples]\nsource = {}\nprovider = {}\n\
             [host.extensions.examples.source_settings]\n{settings}\n\
             [store.skills.catalogs.mine]\ngenerator = \"team\"\nteam = \"core\"\n\n\
             [store.skills.catalogs.echoed]\ngenerator = \"command\"\ncommand = {echo}\n\n\
             [store.skills.catalogs.generated]\ngenerator = \"team_listing\"\nsource = \"team://core\"\n",
            quoted(&agent.to_string_lossy()),
            quoted(&source.to_string_lossy()),
            quoted(provider),
        )
    }

    /// canoa.cfg with the same extension entry and an agent entry whose quota is read by the `listed` reader the usage example
    /// offers, over the agent that lists the models of a recorded Antigravity answer when a session opens.
    pub fn usage_config(source: &Path, provider: &str, settings: &str) -> String {
        let agent = example("stdio_agent", false);
        let fixture = repository().join("crates/canoa-host/tests/fixtures/agy/getuserstatus.json");
        format!(
            "[host.agents.Probe]\nprogram = {}\nargs = [\"--agy\", {}]\nlisten = \"127.0.0.1:0\"\nusage = \"listed\"\n\n\
             [host.extensions.examples]\nsource = {}\nprovider = {}\n\
             [host.extensions.examples.source_settings]\n{settings}",
            quoted(&agent.to_string_lossy()),
            quoted(&fixture.to_string_lossy()),
            quoted(&source.to_string_lossy()),
            quoted(provider),
        )
    }

    /// What the host does with the reader the example offers: it starts with an entry that names it, and once a session has
    /// opened it reads the agent's quota through the script, a bucket for each model the agent listed.
    pub fn check_usage(config: String) {
        let _alone = crate::one_host_at_a_time();
        let hosted = Hosted::start_with_setup(|_| config, &[]);
        let link = hosted.local.open("Probe").expect("a link");
        let dir = hosted.scratch.0.to_string_lossy().into_owned();
        let _session = open_session(&link, &dir);
        let until = std::time::Instant::now() + std::time::Duration::from_secs(30);
        let mut id = 3;
        let report = loop {
            let (report, _) = ask(&link, id, "_coqui_acp/usage", json!({})).expect("answered");
            id += 1;
            if report["buckets"]
                .as_array()
                .is_some_and(|buckets| !buckets.is_empty())
                || std::time::Instant::now() >= until
            {
                break report;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        };
        let buckets = report["buckets"].as_array().expect("buckets");
        // The recorded answer lists thirteen models, each of which the reader made a full bucket of.
        assert_eq!(buckets.len(), 13, "{report}");
        let first = &buckets[0];
        assert_eq!(first["id"], "listed:gemini-4-argon-medium", "{report}");
        assert_eq!(first["unit"], "permille", "{report}");
        assert_eq!(first["remaining"], 1000, "{report}");
        assert_eq!(first["status"], "ok", "{report}");
        assert_eq!(first["source"], "reported", "{report}");
        assert_eq!(
            first["models"],
            json!({"kind": "only", "models": ["gemini-4-argon-medium"]}),
            "{report}"
        );
        assert!(
            buckets.iter().all(|bucket| bucket["id"]
                .as_str()
                .is_some_and(|id| id.starts_with("listed:"))),
            "{report}"
        );
        assert_eq!(report["account"], "Probe", "{report}");
        drop(link);
        hosted.stop();
    }

    /// A loopback server that answers every request with `pong` and the header `X-Probe: 7`, and the address of its page.
    pub fn loopback_server() -> String {
        use std::io::{Read as _, Write as _};

        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("a loopback port");
        let address = listener.local_addr().expect("its address");
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { continue };
                let mut head = Vec::new();
                let mut byte = [0_u8; 1];
                while !head.ends_with(b"\r\n\r\n") && stream.read(&mut byte).is_ok_and(|n| n == 1) {
                    head.push(byte[0]);
                }
                let _ = stream.write_all(
                    b"HTTP/1.1 200 OK\r\nX-Probe: 7\r\nContent-Length: 4\r\nConnection: close\r\n\r\npong",
                );
            }
        });
        format!("http://{address}/ping")
    }

    /// The pip requirements of the SDK's extras `names` (`host`, `http`), as its `pyproject.toml` writes them.
    pub fn extras(names: &[&str]) -> Vec<String> {
        let text =
            std::fs::read_to_string(repository().join("bindings/python/canoa-sdk/pyproject.toml"))
                .expect("the SDK's pyproject.toml");
        let document: toml::Table = text.parse().expect("TOML");
        let table = document["project"]["optional-dependencies"]
            .as_table()
            .expect("the extras");
        names
            .iter()
            .flat_map(|name| table[*name].as_array().expect("an extra").iter())
            .map(|each| each.as_str().expect("a requirement").to_owned())
            .collect()
    }

    /// The entry fields that name the program a reach probe runs: the Python the test names, which prints a line on each stream and
    /// ends with status 3.
    pub fn python_program() -> String {
        let program = std::env::var("CANOA_TEST_PYTHON").unwrap_or_default();
        format!("program = {}\n", quoted(&program))
    }

    /// The entry fields of a probe that runs a script in the machine's own shell (a line on each stream, then status 3).
    pub fn shell_program() -> String {
        let (shell, flag, script) = if cfg!(windows) {
            ("cmd", "/c", "echo out line&echo err line>&2&exit 3")
        } else {
            ("sh", "-c", "echo 'out line'; echo 'err line' >&2; exit 3")
        };
        format!(
            "program = {}\nflag = {}\nscript = {}\n",
            quoted(shell),
            quoted(flag),
            quoted(script)
        )
    }

    /// What the host does when a script provider reaches through it: a catalog generator whose entry names a program (`entry`, the
    /// fields that say which), a folder and an address, and whose generate runs the program, writes and lists a file in the folder,
    /// GETs the address and asks for an environment that does not exist, whose error says `unknown`.
    pub fn check_reach(
        source: &Path,
        settings: &str,
        provider: &str,
        source_id: &str,
        unknown: &str,
        entry: &str,
    ) {
        let url = loopback_server();
        let folder = std::cell::RefCell::new(PathBuf::new());
        let config = |scratch: &Path| {
            let dir = scratch.join("reach-folder");
            std::fs::create_dir_all(&dir).expect("the folder");
            *folder.borrow_mut() = dir.clone();
            let agent = example("stdio_agent", false);
            format!(
                "[host.agents.Probe]\nprogram = {}\nargs = [\"--scripted\"]\n\n\
                 [host.extensions.examples]\nsource = {}\nprovider = {}\n\
                 [host.extensions.examples.source_settings]\n{settings}\n\
                 [store.skills.catalogs.probe]\ngenerator = {}\n{entry}folder = {}\nurl = {}\n",
                quoted(&agent.to_string_lossy()),
                quoted(&source.to_string_lossy()),
                quoted(provider),
                quoted(source_id),
                quoted(&dir.to_string_lossy()),
                quoted(&url),
            )
        };
        let _alone = crate::one_host_at_a_time();
        let hosted = Hosted::start_with_setup(config, &[]);
        let link = hosted.local.open("@control").expect("a link");
        let (catalog, _) = ask(
            &link,
            1,
            "store/catalog",
            json!({"type": "skills", "label": "probe"}),
        )
        .expect("the catalog");
        let result = |name: &str| -> Value {
            let skill = catalog["skills"]
                .as_array()
                .and_then(|skills| skills.iter().find(|each| each["name"] == name))
                .unwrap_or_else(|| panic!("{name} is a skill of {catalog}"));
            serde_json::from_str(skill["description"].as_str().expect("a description"))
                .expect("JSON")
        };
        // 1. A program on this computer: its output on each stream and its status.
        assert_eq!(
            result("run"),
            json!({"stdout": ["out line"], "stderr": ["err line"], "code": 3}),
            "{catalog}"
        );
        // 2. A file written and read back through the host's paths, which the folder then lists.
        assert_eq!(
            result("files"),
            json!({"text": "kept by the host", "names": ["note.txt"]}),
            "{catalog}"
        );
        assert_eq!(
            std::fs::read_to_string(folder.borrow().join("note.txt")).expect("the file"),
            "kept by the host"
        );
        // 3. A GET through the host's route to a loopback server.
        assert_eq!(
            result("web"),
            json!({"status": 200, "header": "7", "body": "pong"}),
            "{catalog}"
        );
        // 4. A place the host does not have.
        let missing = result("unknown");
        assert!(
            missing["text"]
                .as_str()
                .is_some_and(|text| text.contains(unknown)),
            "{missing}"
        );
        if source_id == "reach_probe" {
            assert_eq!(missing["lookup"], true, "{missing}");
        }
        // 5. What a JavaScript provider brings to an engine with no URL, zlib or timers (its probe has this step; Python's has none).
        if catalog["skills"]
            .as_array()
            .is_some_and(|skills| skills.iter().any(|each| each["name"] == "local"))
        {
            assert_eq!(
                result("local"),
                json!({
                    "inflated": "hello hello hello hello",
                    "url": "http://example.org/a/x?y=1#z",
                    "params": "q=a+b",
                    "timer": true,
                    "fetchIsHere": true
                }),
                "{catalog}"
            );
        }
        drop(link);
        hosted.stop();
    }

    /// What a mail backend written in a script, and a script that calls the backends the host loaded, do through the host.
    ///
    /// The consumer (a catalog generator whose entry names `generator`) lists the backends with the SDK's `providers_of`, opens the
    /// mailbox of `backend` through its client (`validate`, `open`, `folders`, `search`, `read`, `thread` and a `send_message` the
    /// backend leaves to the kind's default) and asks for a service nobody declares; `canoa-mail`'s own methods list the backend,
    /// add an account that names it and open its mailbox.
    pub fn check_mail(
        source: &Path,
        settings: &str,
        provider: &str,
        generator: &str,
        backend: &str,
        title: &str,
    ) {
        let config = |_: &Path| {
            let agent = example("stdio_agent", false);
            format!(
                "[host.agents.Probe]\nprogram = {}\nargs = [\"--scripted\"]\n\n\
                 [host.extensions.examples]\nsource = {}\nprovider = {}\n\
                 [host.extensions.examples.source_settings]\n{settings}\n\
                 [store.skills.catalogs.probe]\ngenerator = {}\nbackend = {}\n",
                quoted(&agent.to_string_lossy()),
                quoted(&source.to_string_lossy()),
                quoted(provider),
                quoted(generator),
                quoted(backend),
            )
        };
        let _alone = crate::one_host_at_a_time();
        let hosted = Hosted::start_with_setup(config, &[]);
        let link = hosted.local.open("@control").expect("a link");
        let (catalog, _) = ask(
            &link,
            1,
            "store/catalog",
            json!({"type": "skills", "label": "probe"}),
        )
        .expect("the catalog");
        let result = |name: &str| -> Value {
            let skill = catalog["skills"]
                .as_array()
                .and_then(|skills| skills.iter().find(|each| each["name"] == name))
                .unwrap_or_else(|| panic!("{name} is a skill of {catalog}"));
            serde_json::from_str(skill["description"].as_str().expect("a description"))
                .expect("JSON")
        };
        // 1. The backends the script's host lists: its own, and the ones Canoa carries (a script sees the providers of every library the
        // host loaded). A bundled backend that is added later does not break this.
        let listed = result("backends");
        let ids: Vec<&str> = listed
            .as_array()
            .expect("a list")
            .iter()
            .filter_map(|each| each["id"].as_str())
            .collect();
        assert!(ids.contains(&backend), "{catalog}");
        for bundled in ["ews", "graph", "outlook"] {
            assert!(ids.contains(&bundled), "{bundled} is listed: {catalog}");
        }
        assert!(
            listed
                .as_array()
                .expect("a list")
                .iter()
                .all(|each| each["available"] == true),
            "{catalog}"
        );
        // 2. Its mailbox, called through the SDK's clients.
        assert_eq!(
            result("mailbox"),
            json!({
                "details": ["ana@example.org"],
                "folders": ["Inbox"],
                "found": 2,
                "first": "Noon works.\n",
                "thread": ["m2", "m1"],
                "send": "unsupported",
            }),
            "{catalog}"
        );
        // 3. A service nobody declares.
        let missing = result("missing");
        assert_eq!(missing["lookup"], true, "{missing}");
        assert!(
            missing["text"]
                .as_str()
                .is_some_and(|text| text.contains("no-such-service")),
            "{missing}"
        );
        // 4. canoa-mail lists the backend with the schema it described, adds an account that names it, and opens its mailbox.
        let (accounts, _) = ask(&link, 2, "mail/accounts", json!({})).expect("the accounts");
        let row = accounts["backends"]
            .as_array()
            .and_then(|rows| rows.iter().find(|row| row["id"] == backend))
            .unwrap_or_else(|| panic!("{backend} is a backend of {accounts}"));
        assert_eq!(row["title"], title, "{row}");
        assert_eq!(
            row["schema"]["properties"]["owner"]["type"], "string",
            "{row}"
        );
        let (added, _) = ask(
            &link,
            3,
            "mail/add",
            json!({"name": "work", "backend": backend, "owner": "ana@example.org"}),
        )
        .expect("the account is added");
        assert_eq!(added["account"]["backend"], backend, "{added}");
        let (tested, _) = ask(&link, 4, "mail/test", json!({"name": "work"})).expect("tested");
        assert_eq!(tested["ok"], true, "{tested}");
        assert_eq!(tested["folders"], 1, "{tested}");
        drop(link);
        hosted.stop();
    }

    /// What a script provider that asks its host for providers finds: the catalog generator `generator` of `peer_probe` lists the
    /// `mail_backend` providers (which only the host's own libraries serve) and the `catalog_generator` ones (which the script's own
    /// library serves too), so it must see both, through the one host table its source was given.
    pub fn check_peers(source: &Path, settings: &str, generator: &str) {
        let config = |_: &Path| {
            let agent = example("stdio_agent", false);
            format!(
                "[host.agents.Probe]\nprogram = {}\nargs = [\"--scripted\"]\n\n\
                 [host.extensions.examples]\nsource = {}\nprovider = \"notes_extension_notes\"\n\
                 [host.extensions.examples.source_settings]\n{settings}\n\
                 [store.skills.catalogs.peers]\ngenerator = {}\n",
                quoted(&agent.to_string_lossy()),
                quoted(&source.to_string_lossy()),
                quoted(generator),
            )
        };
        let _alone = crate::one_host_at_a_time();
        let hosted = Hosted::start_with_setup(config, &[]);
        let link = hosted.local.open("@control").expect("a link");
        let (catalog, _) = ask(
            &link,
            1,
            "store/catalog",
            json!({"type": "skills", "label": "peers"}),
        )
        .expect("the catalog");
        let keys = |name: &str| -> Vec<String> {
            let skill = catalog["skills"]
                .as_array()
                .and_then(|skills| skills.iter().find(|each| each["name"] == name))
                .unwrap_or_else(|| panic!("{name} is a skill of {catalog}"));
            serde_json::from_str(skill["description"].as_str().expect("a description"))
                .expect("a list of keys")
        };
        let mail = keys("mail");
        // The host's own libraries (canoa-microsoft-mail's three backends) are beside the script's own source's providers.
        for backend in ["ews", "graph", "outlook"] {
            assert!(
                mail.iter().any(|key| key.contains(backend)),
                "{backend} is among the mail backends the script sees: {mail:?}"
            );
        }
        let own = keys("own");
        assert!(
            own.iter().any(|key| key.contains(generator)),
            "the script's own library is found too: {own:?}"
        );
        drop(link);
        hosted.stop();
    }

    /// What the host says of the examples: the Store types its extension adds, and the agent row its vendor describes.
    pub fn check(config: String) {
        let _alone = crate::one_host_at_a_time();
        let hosted = Hosted::start_with_setup(|_| config, &[]);
        let link = hosted.local.open("@control").expect("a link");
        let (types, _) = ask(&link, 1, "store/extensions", json!({})).expect("the types");
        // The host's own extension lists its types too (Secret providers): this one is found by what it adds.
        let notes = types["types"]
            .as_array()
            .expect("types")
            .iter()
            .find(|each| each["id"] == "notes")
            .unwrap_or_else(|| panic!("the extension's type is listed: {types}"));
        assert_eq!(notes["extension_title"], "Notes");
        assert_eq!(notes["publisher"], "Example publisher");
        assert_eq!(notes["icon"], "extension");
        let (listed, _) = ask(&link, 2, "providers/list", json!({})).expect("the agents");
        let quill = listed["providers"]
            .as_array()
            .expect("rows")
            .iter()
            .find(|row| row["id"] == "quill")
            .unwrap_or_else(|| panic!("the vendor's agent is listed: {listed}"));
        assert_eq!(quill["title"], "Quill");
        assert_eq!(quill["program"], "Quill Agent");
        assert_eq!(quill["vendor"], "quill-labs");
        assert_eq!(quill["aos"], "quill");
        assert_eq!(quill["model_variable"], "QUILL_MODEL");
        assert_eq!(
            quill["standards"],
            json!([{"id": "quill-key", "title": "Quill API key"}])
        );
        assert_eq!(quill["names"], json!(["quill-agent"]));
        assert_eq!(
            quill["modes"],
            json!([{"id": "ask", "title": "Ask"}, {"id": "code", "title": "Code"}])
        );
        assert!(
            quill["mark"]
                .as_str()
                .is_some_and(|mark| mark.starts_with("<svg")),
            "{quill}"
        );
        assert_eq!(quill["origin"], "examples");
        // One library serves a profile item, a page of Settings and a tab of the panel, which the host lists as any extension's.
        let (items, _) = ask(&link, 3, "profile_items/list", json!({})).expect("the items");
        let region = items["items"]
            .as_array()
            .expect("items")
            .iter()
            .find(|row| row["id"] == "region")
            .unwrap_or_else(|| panic!("the item is listed: {items}"));
        assert_eq!(region["origin"], "examples");
        assert_eq!(region["harnesses"], json!(["claude-code"]));
        assert_eq!(region["schema"]["required"], json!(["name"]));
        assert_eq!(region["form"]["fields"]["name"]["placeholder"], "eu-west");
        let (sections, _) = ask(&link, 4, "settings/sections", json!({})).expect("the sections");
        let page = sections["sections"]
            .as_array()
            .expect("sections")
            .iter()
            .find(|row| row["id"] == "region")
            .unwrap_or_else(|| panic!("the section is listed: {sections}"));
        assert_eq!(page["title"], "Region");
        assert_eq!(page["group"], "Team");
        assert_eq!(page["stored"], "config");
        let (tabs, _) = ask(&link, 5, "panel_tabs/list", json!({})).expect("the tabs");
        let builds = tabs["tabs"]
            .as_array()
            .expect("tabs")
            .iter()
            .find(|row| row["id"] == "builds")
            .unwrap_or_else(|| panic!("the tab is listed: {tabs}"));
        assert_eq!(builds["shows"], "log");
        let docs = tabs["tabs"]
            .as_array()
            .expect("tabs")
            .iter()
            .find(|row| row["id"] == "docs")
            .unwrap_or_else(|| panic!("the page tab is listed: {tabs}"));
        assert_eq!(docs["shows"], "page");
        assert_eq!(docs["url"], "http://127.0.0.1:4100/docs");
        assert_eq!(docs["origin"], "examples");
        let summary = tabs["tabs"]
            .as_array()
            .expect("tabs")
            .iter()
            .find(|row| row["id"] == "summary")
            .unwrap_or_else(|| panic!("the surface tab is listed: {tabs}"));
        assert_eq!(summary["shows"], "surface");
        assert_eq!(summary["place"], "side_panel");
        assert_eq!(summary["refresh_seconds"], 10);
        let (drawn, _) = ask(
            &link,
            61,
            "panel_tabs/render",
            json!({"id": "summary", "folder": "/work", "state": {"summary": {"count": 4}}}),
        )
        .expect("the surface");
        assert_eq!(
            drawn["messages"][0]["createSurface"]["components"][1]["text"],
            "/work"
        );
        assert_eq!(drawn["messages"][1]["updateDataModel"]["value"], 4);
        let (acted, _) = ask(
            &link,
            62,
            "panel_tabs/act",
            json!({"id": "summary", "name": "check", "surfaceId": "summary", "context": {"count": 4}}),
        ).expect("the action update");
        assert_eq!(acted["messages"][0]["updateDataModel"]["value"], 5);
        let (tail, _) = ask(
            &link,
            6,
            "panel_tabs/tail",
            json!({"id": "builds", "lines": 1}),
        )
        .expect("the tail");
        assert_eq!(tail["text"], "build 42 failed\n");
        let (notifiers, _) = ask(&link, 20, "notify/notifiers", json!({})).expect("the notifiers");
        let chat = notifiers["providers"]
            .as_array()
            .expect("providers")
            .iter()
            .find(|row| row["id"] == "teamchat")
            .unwrap_or_else(|| panic!("the notifier is offered: {notifiers}"));
        assert_eq!(chat["title"], "Team chat");
        assert_eq!(chat["origin"], "examples");

        // The same library offers a viewer for `.stamp` files, which the host lists and which draws a file the host read: its name and
        // bytes reach the script, and its path does not.
        let (viewers, _) = ask(&link, 60, "file_viewers/list", json!({})).expect("the viewers");
        let stamp = viewers["viewers"]
            .as_array()
            .expect("viewers")
            .iter()
            .find(|row| row["id"] == "stamp")
            .unwrap_or_else(|| panic!("the viewer is listed: {viewers}"));
        assert_eq!(stamp["title"], "Stamp");
        assert_eq!(stamp["shows"], "surface");
        assert_eq!(stamp["extensions"], json!(["stamp"]));
        assert_eq!(stamp["priority"], 20);
        assert_eq!(stamp["origin"], "examples");
        let folder =
            std::env::temp_dir().join(format!("canoa-script-viewer-{}", std::process::id()));
        std::fs::create_dir_all(&folder).expect("folder");
        let file = folder.join("note.stamp");
        std::fs::write(&file, "approved\n").expect("file");
        let (drawn, _) = ask(
            &link,
            61,
            "file_viewers/render",
            json!({"id": "stamp", "path": file.to_string_lossy()}),
        )
        .expect("the drawing");
        assert_eq!(drawn["shows"], "surface", "{drawn}");
        let text = &drawn["messages"][0]["createSurface"]["components"][0]["text"];
        assert_eq!(text, "note.stamp: approved", "{drawn}");
        let named = folder
            .file_name()
            .and_then(|name| name.to_str())
            .expect("a name");
        assert!(
            !drawn.to_string().contains(named),
            "the path is not given to a viewer: {drawn}"
        );
        let _ = std::fs::remove_dir_all(&folder);
        // The generators the library offers answer a Skills catalog: its own, then the host's command generator, which runs a
        // program through the spawner the host hands it.
        let skills = |id: u64, label: &str| {
            let (listed, _) = ask(
                &link,
                id,
                "store/catalog",
                json!({"type": "skills", "label": label}),
            )
            .unwrap_or_else(|why| panic!("{label}: {why}"));
            listed
        };
        let mine = skills(7, "mine");
        assert_eq!(mine["generator"], "team", "{mine}");
        assert_eq!(mine["skills"][0]["name"], "from-core", "{mine}");
        let echoed = skills(8, "echoed");
        assert_eq!(echoed["generator"], "command", "{echoed}");
        assert_eq!(echoed["skills"][0]["name"], "from-file", "{echoed}");
        // The scheme and the generator the library adds: the generator reads `team://core/skills.json` through the host, which asks the
        // scheme's provider for it.
        let generated = skills(10, "generated");
        assert_eq!(generated["skills"][0]["name"], "from-core", "{generated}");
        let (schemes, _) = ask(&link, 11, "content/schemes", json!({})).expect("the schemes");
        let team = schemes["schemes"]
            .as_array()
            .expect("schemes")
            .iter()
            .find(|row| row["scheme"] == "team")
            .unwrap_or_else(|| panic!("the scheme is listed: {schemes}"));
        assert_eq!(team["provider"], "team_files");
        assert_eq!(team["extension"], "examples");
        assert!(
            schemes["generators"]
                .as_array()
                .expect("generators")
                .iter()
                .any(|row| row["id"] == "team_listing" && row["source"] == "required"),
            "{schemes}"
        );
        let (read, _) = ask(
            &link,
            12,
            "content/read",
            json!({"uri": "team://other/skills.json"}),
        )
        .expect("read through the scheme");
        assert!(
            read["text"]
                .as_str()
                .is_some_and(|text| text.contains("from-other")),
            "{read}"
        );
        drop(link);
        hosted.stop();
    }

    /// What the host does with an account maker an extension offers: Codex lists the kind and its way to sign in, `canoa accounts
    /// add` signs an account in through the library (the key typed into the form, resting in the store alone), and a session on the
    /// account starts a Codex stand-in given the address the account holds and a key.
    pub fn check_account_maker(source: &Path, settings: &str) {
        use std::io::Write as _;
        use std::process::Stdio;

        use canoa_host::ACCOUNT_META;

        use crate::support::{Host, Scratch, cwd, host_command, with_link};

        const KEY: &str = "sk-standin-gateway";
        let scratch = Scratch::new();
        let program = scratch
            .0
            .join(format!("codex{}", std::env::consts::EXE_SUFFIX));
        std::fs::copy(example("harness_standin", false), &program).expect("the stand-in");
        let config = scratch.0.join("canoa.cfg");
        std::fs::write(
            &config,
            format!(
                "[secrets]\naccounts = \"file\"\n\n\
                 [host.agents.Codex]\nharness = \"codex\"\nexecutable = {}\n\n\
                 [host.extensions.examples]\nsource = {}\nprovider = \"standin_gateway_accounts\"\n\
                 [host.extensions.examples.source_settings]\n{settings}",
                quoted(&program.to_string_lossy()),
                quoted(&source.to_string_lossy()),
            ),
        )
        .expect("canoa.cfg");
        let home = scratch.0.join("home");
        let canoa = |args: &[&str], input: &str| {
            let mut child = host_command()
                .args(args)
                .arg("--config")
                .arg(&config)
                .env("AGENTIC_PEER_HOME", &home)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()
                .expect("canoa runs");
            let mut stdin = child.stdin.take().expect("its input");
            let _ = stdin.write_all(input.as_bytes());
            drop(stdin);
            let done = child.wait_with_output().expect("canoa ends");
            (
                done.status.success(),
                format!(
                    "{}{}",
                    String::from_utf8_lossy(&done.stdout),
                    String::from_utf8_lossy(&done.stderr)
                ),
            )
        };
        // The kind the library makes is its own provider's: asked for no method, the command lists them.
        let (_, listed) = canoa(
            &[
                "accounts",
                "add",
                "gw",
                "--provider",
                "standin_gateway_accounts",
            ],
            "",
        );
        assert!(listed.contains("standin-key"), "{listed}");
        let address = "http://127.0.0.1:9/v1";
        let (made, said) = canoa(
            &[
                "accounts",
                "add",
                "gw",
                "--provider",
                "standin_gateway_accounts",
                "--method",
                "standin-key",
                "--input",
                &format!("base_url={address}"),
            ],
            &format!("{KEY}\n"),
        );
        assert!(
            made && said.contains("added gw (standin-gateway)"),
            "{said}"
        );
        let text = std::fs::read_to_string(&config).expect("canoa.cfg");
        assert!(
            text.contains(address) && !text.contains(KEY),
            "the address is the account's setting and the key rests in the store alone: {text}"
        );
        std::fs::write(
            &config,
            text.replace(
                "[host.agents.Codex]\n",
                "[host.agents.Codex]\naccounts = [\"gw\"]\n",
            ),
        )
        .expect("the entry offers the account");
        let record = scratch.0.join("record.jsonl");
        let config_text = std::fs::read_to_string(&config).expect("canoa.cfg");
        let env = vec![("STANDIN_RECORD", record.clone().into_os_string())];
        let (host, log) = Host::start_logged(scratch, &config_text, 1, &env);
        let client = crate::support::key();
        host.pair(&client);
        let dir = cwd(&host.scratch);
        let answer = with_link(host.url("Codex"), &client, host.peer, |rpc| {
            let answer = rpc
                .request(
                    "initialize",
                    json!({"protocolVersion": 1, "clientCapabilities": {}, "_meta": {ACCOUNT_META: "gw"}}),
                )
                .expect("initialized on the account");
            rpc.request("session/new", json!({"cwd": dir, "mcpServers": []}))
                .expect("a session opens");
            answer
        })
        .expect("served");
        assert_eq!(
            answer["_meta"][ACCOUNT_META],
            json!({"name": "gw", "kind": "standin-gateway"}),
            "{answer}"
        );
        let until = std::time::Instant::now() + std::time::Duration::from_secs(60);
        let started = loop {
            let started: Vec<Value> = std::fs::read_to_string(&record)
                .unwrap_or_default()
                .lines()
                .filter_map(|line| serde_json::from_str(line).ok())
                .collect();
            if !started.is_empty() || std::time::Instant::now() >= until {
                break started;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        };
        let codex = started
            .iter()
            .find(|each| each["args"].to_string().contains("app-server"))
            .unwrap_or_else(|| panic!("Codex started: {started:?}"));
        assert!(
            codex["args"].to_string().contains(address),
            "Codex was given the account's address: {codex}"
        );
        let logged = std::fs::read_to_string(&log).unwrap_or_default();
        assert!(!logged.contains(KEY), "{logged}");
        drop(host);
    }

    /// A proxy stand-in on loopback that refuses every tunnel (`403`) and records the request line it was asked for. Its address and
    /// the lines it has seen.
    pub fn proxy_standin() -> (String, std::sync::Arc<std::sync::Mutex<Vec<String>>>) {
        use std::io::{Read as _, Write as _};
        use std::sync::{Arc, Mutex};

        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("a loopback port");
        let address = listener.local_addr().expect("its address").to_string();
        let seen = Arc::new(Mutex::new(Vec::new()));
        let held = Arc::clone(&seen);
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { continue };
                let mut head = Vec::new();
                let mut byte = [0_u8; 1];
                while !head.ends_with(
                    b"

",
                ) && stream.read(&mut byte).is_ok_and(|n| n == 1)
                {
                    head.push(byte[0]);
                }
                let text = String::from_utf8_lossy(&head).into_owned();
                held.lock()
                    .expect("not poisoned")
                    .push(text.lines().next().unwrap_or_default().to_owned());
                let _ = stream.write_all(
                    b"HTTP/1.1 403 Forbidden
Content-Length: 0
Connection: close

",
                );
            }
        });
        (address, seen)
    }

    /// What a script account provider reaches through the host: `canoa accounts add` signs an account in, and the sign-in's request goes
    /// out by the host's own route (no account exists yet), to a server that answers with the key. The plan of each of two accounts is
    /// then asked of the script (`usage/read`), which fetches the address the account holds: the account with no route reaches the
    /// server itself, and the account whose `route` names a proxy that refuses every tunnel is refused with the route's word `proxy`
    /// and never reaches the server, the proxy having been asked for a tunnel to its address.
    pub fn check_account_route(source: &Path, settings: &str, provider: &str) {
        use std::process::Stdio;

        use crate::support::{Scratch, antigravity_entry, host_command};

        let backend = loopback_server();
        let address = backend.trim_end_matches("/ping").to_owned();
        let (proxy, seen) = proxy_standin();
        let scratch = Scratch::new();
        let program = scratch
            .0
            .join(format!("codex{}", std::env::consts::EXE_SUFFIX));
        std::fs::copy(example("harness_standin", false), &program).expect("the stand-in");
        let config = scratch.0.join("canoa.cfg");
        std::fs::write(
            &config,
            format!(
                "[secrets]\naccounts = \"file\"\n\n\
                 [host.agents.Codex]\nharness = \"codex\"\nexecutable = {}\n{}\n\
                 [host.extensions.examples]\nsource = {}\nprovider = {}\n\
                 [host.extensions.examples.source_settings]\n{settings}",
                quoted(&program.to_string_lossy()),
                antigravity_entry(&scratch.0, &program),
                quoted(&source.to_string_lossy()),
                quoted(provider),
            ),
        )
        .expect("canoa.cfg");
        let home = scratch.0.join("home");
        let canoa = |args: &[&str]| {
            let done = host_command()
                .args(args)
                .arg("--config")
                .arg(&config)
                .env("AGENTIC_PEER_HOME", &home)
                .stdin(Stdio::null())
                .output()
                .expect("canoa runs");
            (
                done.status.success(),
                format!(
                    "{}{}",
                    String::from_utf8_lossy(&done.stdout),
                    String::from_utf8_lossy(&done.stderr)
                ),
            )
        };
        for name in ["direct", "routed"] {
            let (made, said) = canoa(&[
                "accounts",
                "add",
                name,
                "--provider",
                provider,
                "--method",
                "loopback-ask",
                "--input",
                &format!("base_url={address}"),
            ]);
            assert!(
                made && said.contains(&format!("added {name} (loopback-gateway)")),
                "{said}"
            );
        }
        assert!(
            seen.lock().expect("not poisoned").is_empty(),
            "a sign-in leaves by the host's own route, which names no proxy: {:?}",
            seen.lock().expect("not poisoned")
        );
        // The second account names the route: a proxy the host sends loopback through too.
        let text = std::fs::read_to_string(&config).expect("canoa.cfg");
        let text = text.replacen(
            "[host.accounts.routed]\n",
            "[host.accounts.routed]\nroute = \"corp\"\n",
            1,
        );
        assert!(text.contains("route = \"corp\""), "{text}");
        let text = format!(
            "{text}\n[network.routes.corp]\nprovider = \"manual\"\n\
             settings = {{ http_proxy = {}, no_proxy = [\"<-loopback>\"] }}\n",
            quoted(&proxy)
        );
        let _alone = crate::one_host_at_a_time();
        let hosted = Hosted::start_in_setup(scratch, |_| text, &[]);
        let link = hosted.local.open("@control").expect("a link");
        let read = |id: u64, name: &str| {
            ask(&link, id, "usage/read", json!({"account": name})).map(|(answer, _)| {
                answer["account"]["unsupported_because"]
                    .as_str()
                    .unwrap_or_default()
                    .to_owned()
            })
        };
        assert_eq!(
            read(1, "direct").expect("answered"),
            "the gateway said pong"
        );
        assert!(
            seen.lock().expect("not poisoned").is_empty(),
            "an account with no route reaches the address directly: {:?}",
            seen.lock().expect("not poisoned")
        );
        let refused = read(2, "routed").expect_err("the route's proxy refuses the tunnel");
        assert!(
            refused.to_string().contains("the proxy refused"),
            "the script was refused with the route's word: {refused}"
        );
        let lines = seen.lock().expect("not poisoned").clone();
        let host_port = address.trim_start_matches("http://");
        assert!(
            lines
                .iter()
                .any(|line| line.starts_with(&format!("CONNECT {host_port} "))),
            "the proxy was asked for a tunnel to the address the script fetched: {lines:?}"
        );
        drop(link);
        hosted.stop();
    }

    /// What a script account provider is given when it asks the host for an egress. Three accounts ask for the route of their own scope
    /// and for the route `corp` (a proxy that refuses every tunnel and records what it was asked): one that names no route, one that
    /// names `corp`, and one that names none but is the one account `corp` is shared with. The first is given its own (the server,
    /// directly) and told there is no egress `corp`, as it would be for a route the host lacks; the second is given `corp` both ways;
    /// the third is given its own and, by the person's grant, `corp`.
    pub fn check_egress(source: &Path, settings: &str, provider: &str) {
        use std::process::Stdio;

        use crate::support::{Scratch, antigravity_entry, host_command};

        let backend = loopback_server();
        let address = backend.trim_end_matches("/ping").to_owned();
        let (proxy, seen) = proxy_standin();
        let scratch = Scratch::new();
        let program = scratch
            .0
            .join(format!("codex{}", std::env::consts::EXE_SUFFIX));
        std::fs::copy(example("harness_standin", false), &program).expect("the stand-in");
        let config = scratch.0.join("canoa.cfg");
        std::fs::write(
            &config,
            format!(
                "[secrets]\naccounts = \"file\"\n\n\
                 [host.agents.Codex]\nharness = \"codex\"\nexecutable = {}\n{}\n\
                 [host.extensions.examples]\nsource = {}\nprovider = {}\n\
                 [host.extensions.examples.source_settings]\n{settings}",
                quoted(&program.to_string_lossy()),
                antigravity_entry(&scratch.0, &program),
                quoted(&source.to_string_lossy()),
                quoted(provider),
            ),
        )
        .expect("canoa.cfg");
        let home = scratch.0.join("home");
        let canoa = |args: &[&str]| {
            let done = host_command()
                .args(args)
                .arg("--config")
                .arg(&config)
                .env("AGENTIC_PEER_HOME", &home)
                .stdin(Stdio::null())
                .output()
                .expect("canoa runs");
            (
                done.status.success(),
                format!(
                    "{}{}",
                    String::from_utf8_lossy(&done.stdout),
                    String::from_utf8_lossy(&done.stderr)
                ),
            )
        };
        for name in ["plain", "routed", "partner"] {
            let (made, said) = canoa(&[
                "accounts",
                "add",
                name,
                "--provider",
                provider,
                "--method",
                "probe-address",
                "--input",
                &format!("base_url={address}"),
            ]);
            assert!(made, "{said}");
        }
        let text = std::fs::read_to_string(&config).expect("canoa.cfg");
        let text = text.replacen(
            "[host.accounts.routed]\n",
            "[host.accounts.routed]\nroute = \"corp\"\n",
            1,
        );
        assert!(text.contains("route = \"corp\""), "{text}");
        let text = format!(
            "{text}\n[network.routes.corp]\nprovider = \"manual\"\nshare_with = [\"account:partner\"]\n\
             settings = {{ http_proxy = {}, no_proxy = [\"<-loopback>\"] }}\n",
            quoted(&proxy)
        );
        let _alone = crate::one_host_at_a_time();
        let hosted = Hosted::start_in_setup(scratch, |_| text, &[]);
        let link = hosted.local.open("@control").expect("a link");
        let read = |id: u64, name: &str| {
            ask(&link, id, "usage/read", json!({"account": name}))
                .map(|(answer, _)| {
                    answer["account"]["unsupported_because"]
                        .as_str()
                        .unwrap_or_default()
                        .to_owned()
                })
                .expect("answered")
        };
        let tunnels = || {
            seen.lock()
                .expect("not poisoned")
                .iter()
                .filter(|line| line.starts_with("CONNECT "))
                .count()
        };

        // No route of its own: its own egress is the host's (the server answers), and `corp` is one the host does not give it.
        let plain = read(1, "plain");
        assert!(
            plain.starts_with("own=200:pong | corp=UnknownEgressError: no egress corp"),
            "{plain}"
        );
        assert_eq!(tunnels(), 0, "nothing of it reached the proxy: {plain}");

        // Its route is `corp`: both asks are for the route it uses, through the proxy that refuses the tunnel.
        let routed = read(2, "routed");
        assert_eq!(
            routed.matches("ConnectionError: the proxy refused").count(),
            2,
            "{routed}"
        );
        assert_eq!(tunnels(), 2, "{routed}");

        // No route of its own, and `corp` shared with it: its own is the server, and `corp` is the proxy.
        let partner = read(3, "partner");
        assert!(
            partner.starts_with("own=200:pong | corp=ConnectionError: the proxy refused"),
            "{partner}"
        );
        assert_eq!(tunnels(), 3, "{partner}");
        let lines = seen.lock().expect("not poisoned").clone();
        let host_port = address.trim_start_matches("http://");
        assert!(
            lines
                .iter()
                .all(|line| line.starts_with(&format!("CONNECT {host_port} "))),
            "every tunnel was asked for the address the script fetched: {lines:?}"
        );
        drop(link);
        hosted.stop();
    }

    /// What a script account provider is given when it asks the host for secrets. The home's store (made by `canoa setup`, a stand-in
    /// of the test's own, never the person's) holds four secrets: `own-key`, which the account `keyed`'s settings name as
    /// `{secret:own-key}`; `theirs`, which the account `other`'s settings name; `shared`, which the person shared with the account
    /// `partner` by name; and `unnamed`, which nothing names. Each account asks for every id, and is given its own and what was
    /// shared with it and told of all the rest that the host holds no such secret, in the words it uses for an id the store lacks.
    pub fn check_secret(source: &Path, settings: &str, provider: &str) {
        use std::process::Stdio;

        use crate::support::{Scratch, antigravity_entry, host_command};

        const VALUES: [(&str, &str); 4] = [
            ("own-key", "v-own-91ab-not-real"),
            ("theirs", "v-theirs-7c2d-not-real"),
            ("shared", "v-shared-55ef-not-real"),
            ("unnamed", "v-unnamed-1234-not-real"),
        ];
        let given = |value: &str| {
            format!(
                "ok:{}:{}",
                value.chars().count(),
                value.chars().map(u64::from).sum::<u64>()
            )
        };

        let scratch = Scratch::new();
        let program = scratch
            .0
            .join(format!("codex{}", std::env::consts::EXE_SUFFIX));
        std::fs::copy(example("harness_standin", false), &program).expect("the stand-in");
        let home = scratch.0.join("home");
        std::fs::create_dir_all(&home).expect("a home");
        let run = |config: &Path, args: &[&str], input: Option<&str>| {
            let mut command = host_command();
            command
                .args(args)
                .arg("--config")
                .arg(config)
                .env("AGENTIC_PEER_HOME", &home)
                .stdin(if input.is_some() {
                    Stdio::piped()
                } else {
                    Stdio::null()
                })
                .stdout(Stdio::piped())
                .stderr(Stdio::piped());
            let mut child = command.spawn().expect("canoa runs");
            if let Some(line) = input {
                use std::io::Write as _;
                writeln!(child.stdin.take().expect("piped"), "{line}").expect("a line");
            }
            let done = child.wait_with_output().expect("canoa ends");
            (
                done.status.success(),
                format!(
                    "{}{}",
                    String::from_utf8_lossy(&done.stdout),
                    String::from_utf8_lossy(&done.stderr)
                ),
            )
        };
        // Each secret is put in the store by the setup need of the proxy extension that names it.
        for (id, value) in VALUES {
            let setup = scratch.0.join(format!("setup-{id}.cfg"));
            std::fs::write(
                &setup,
                format!(
                    "[secrets]\naccounts = \"file\"\n\n[ext.proxy]\nenabled = true\nupstream = \"corp.example:8080\"\n\
                     upstream_user = \"svc\"\nupstream_password_secret = {}\n",
                    quoted(id)
                ),
            )
            .expect("a setup configuration");
            let (stored, said) = run(&setup, &["setup", "proxy.upstream_password"], Some(value));
            assert!(stored, "{id}: {said}");
            assert!(!said.contains(value), "{id}: the value was echoed: {said}");
        }

        let config = scratch.0.join("canoa.cfg");
        std::fs::write(
            &config,
            format!(
                "[secrets]\naccounts = \"file\"\n\n\
                 [host.agents.Codex]\nharness = \"codex\"\nexecutable = {}\n{}\n\
                 [host.extensions.examples]\nsource = {}\nprovider = {}\n\
                 [host.extensions.examples.source_settings]\n{settings}",
                quoted(&program.to_string_lossy()),
                antigravity_entry(&scratch.0, &program),
                quoted(&source.to_string_lossy()),
                quoted(provider),
            ),
        )
        .expect("canoa.cfg");
        for name in ["keyed", "other", "partner"] {
            let (made, said) = run(
                &config,
                &[
                    "accounts",
                    "add",
                    name,
                    "--provider",
                    provider,
                    "--method",
                    "probe-secrets",
                    "--input",
                    "base_url=http://127.0.0.1:9",
                ],
                None,
            );
            assert!(made, "{said}");
        }
        // The settings of two accounts name a secret of the host, as a setting of an account does; the person shares `shared` with the
        // third by the name its table has in canoa.cfg.
        let mut text = std::fs::read_to_string(&config).expect("canoa.cfg");
        for (account, id) in [("keyed", "own-key"), ("other", "theirs")] {
            let header = format!("[host.accounts.{account}.settings]\n");
            assert!(text.contains(&header), "{text}");
            text = text.replacen(
                &header,
                &format!("{header}token_ref = \"{{secret:{id}}}\"\n"),
                1,
            );
        }
        text.push_str("\n[host.secrets.shared]\nshare_with = [\"account:partner\"]\n");
        std::fs::write(&config, &text).expect("canoa.cfg");

        let _alone = crate::one_host_at_a_time();
        let hosted = Hosted::start_in_setup(scratch, |_| text, &[]);
        let link = hosted.local.open("@control").expect("a link");
        let read = |id: u64, name: &str| {
            ask(&link, id, "usage/read", json!({"account": name}))
                .map(|(answer, _)| {
                    answer["account"]["unsupported_because"]
                        .as_str()
                        .unwrap_or_default()
                        .to_owned()
                })
                .expect("answered")
        };
        let lacks = |id: &str| format!("{id}=UnknownSecretError: no secret {id}");
        let value_of = |id: &str| VALUES.iter().find(|(each, _)| *each == id).expect("held").1;
        let line = |held: &[&str]| {
            ["own-key", "theirs", "shared", "unnamed", "ghost"]
                .iter()
                .map(|id| {
                    if held.contains(id) {
                        format!("{id}={}", given(value_of(id)))
                    } else {
                        lacks(id)
                    }
                })
                .collect::<Vec<_>>()
                .join(" | ")
        };
        let keyed = read(1, "keyed");
        assert_eq!(keyed, line(&["own-key"]), "{keyed}");
        let other = read(2, "other");
        assert_eq!(other, line(&["theirs"]), "{other}");
        let partner = read(3, "partner");
        assert_eq!(partner, line(&["shared"]), "{partner}");
        for (_, value) in VALUES {
            assert!(
                ![&keyed, &other, &partner]
                    .iter()
                    .any(|said| said.contains(value)),
                "a value was put in a reply"
            );
        }
        drop(link);
        hosted.stop();
    }

    /// What an extension written with the SDK's `ExtensionContribution` and `HostDaemon` does in the host: the variable it contributes
    /// reaches the program its daemon keeps, the host waits for the daemon (it is `required`) and finds it ready, its credential is
    /// made by the host and handed to the program, and what the plan publishes is in force while it runs, with the port it announced.
    /// `settings` are the source's; `provider` is any provider of the library, which the entry names.
    pub fn check_beacon(source: &Path, settings: &str, provider: &str) {
        let _alone = crate::one_host_at_a_time();
        let standin = example("daemon_standin", false);
        let agent = example("stdio_agent", false);
        let hosted = Hosted::start_with_setup(
            |scratch| {
                format!(
                    "[host.agents.Probe]\nprogram = {}\nargs = [\"--scripted\"]\n\n\
                     [host.extensions.examples]\nsource = {}\nprovider = {}\n\
                     [host.extensions.examples.source_settings]\n{settings}\n\
                     [ext.beacon]\ngreeting = \"good morning\"\nprogram = {}\nstate = {}\n",
                    quoted(&agent.to_string_lossy()),
                    quoted(&source.to_string_lossy()),
                    quoted(provider),
                    quoted(&standin.to_string_lossy()),
                    quoted(&scratch.join("beacon").to_string_lossy()),
                )
            },
            &[],
        );
        // The host serves once the daemon is ready, and what it publishes is in force a moment after.
        let until = std::time::Instant::now() + std::time::Duration::from_secs(20);
        let read = loop {
            let read = layers_of(&hosted.scratch.0.join("canoa.cfg"));
            let published = read["layers"].as_array().is_some_and(|layers| {
                layers
                    .iter()
                    .any(|layer| layer["id"] == "ext-defaults:beacon.relay")
            });
            if published || std::time::Instant::now() >= until {
                break read;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        };
        let layers = read["layers"].as_array().expect("layers");
        let layer = |id: &str| {
            layers
                .iter()
                .find(|layer| layer["id"] == id)
                .unwrap_or_else(|| {
                    let ids: Vec<&Value> = layers.iter().map(|layer| &layer["id"]).collect();
                    panic!("no layer {id} among {ids:?}")
                })
        };
        // What the extension shares is under its `[ext.beacon]` in a layer of defaults, read-only, named for the extension.
        let own = layer("ext-defaults:beacon");
        assert_eq!(own["role"], "defaults", "{own}");
        assert_eq!(own["extension"], "beacon", "{own}");
        assert_eq!(own["document"]["ext"]["beacon"]["label"], "Beacon", "{own}");
        // The daemon went ready: its layer is in force, with the port the process announced in place of `{port}`.
        let published = layer("ext-defaults:beacon.relay");
        let endpoint = published["document"]["ext"]["beacon"]["endpoint"]
            .as_str()
            .unwrap_or_else(|| panic!("the daemon published an endpoint: {published}"));
        let port: u16 = endpoint
            .strip_prefix("127.0.0.1:")
            .and_then(|port| port.parse().ok())
            .unwrap_or_else(|| panic!("an address on loopback: {endpoint}"));
        std::net::TcpStream::connect(("127.0.0.1", port)).expect("the daemon listens there");
        // The program the host started was given the variables the contribution made, in order, and the credential the host made.
        let state = hosted.scratch.0.join("beacon").join("relay");
        let seen = |name: &str| {
            std::fs::read_to_string(state.join(format!("env-{name}")))
                .unwrap_or_else(|error| panic!("the daemon recorded {name}: {error}"))
        };
        assert_eq!(seen("BEACON_GREETING"), "good morning");
        let separator = if cfg!(windows) { ";" } else { ":" };
        assert_eq!(seen("BEACON_PATH"), format!("one{separator}two"));
        assert_eq!(
            seen("BEACON_CREDENTIAL").len(),
            64,
            "made at random by the host"
        );
        let starts = std::fs::read_to_string(state.join("starts")).expect("it started");
        assert_eq!(starts.lines().count(), 1, "started once: {starts}");
        // The running host's own control link lists the same layers as `canoa control` does, the extension's and its daemon's too.
        let link = hosted.local.open("@control").expect("a link");
        let (served, _) = ask(&link, 1, "config/layers", json!({})).expect("the layers");
        let ids: Vec<&str> = served["layers"]
            .as_array()
            .expect("layers")
            .iter()
            .filter_map(|layer| layer["id"].as_str())
            .collect();
        for id in ["ext-defaults:beacon", "ext-defaults:beacon.relay"] {
            assert!(
                ids.contains(&id),
                "{id} is a layer of the running host: {ids:?}"
            );
        }
        drop(link);
        hosted.stop();
    }

    /// A host that loaded the knowledge providers `{prefix}_docs` (global, reads) and `{prefix}_handbook` (tied to the overlay `team`,
    /// searches only) from `source`: `kb/offers` lists them with what they cover, and `kb/test` searches and reads them through the host.
    pub fn check_knowledge(source: &Path, settings: &str, prefix: &str) {
        let _alone = crate::one_host_at_a_time();
        let agent = example("stdio_agent", false);
        let hosted = Hosted::start_with_setup(
            |_| {
                format!(
                    "[host.agents.Probe]\nprogram = {}\nargs = [\"--scripted\"]\n\n\
                     [host.extensions.examples]\nsource = {}\nprovider = \"notes_extension_notes\"\n\
                     [host.extensions.examples.source_settings]\n{settings}\n",
                    quoted(&agent.to_string_lossy()),
                    quoted(&source.to_string_lossy()),
                )
            },
            &[],
        );
        let link = hosted.local.open("@control").expect("a link");
        let (offers, _) = ask(&link, 1, "kb/offers", json!({})).expect("the offers");
        let row = |id: &str| -> Value {
            offers["providers"]
                .as_array()
                .and_then(|rows| rows.iter().find(|row| row["id"] == id))
                .cloned()
                .unwrap_or_else(|| panic!("{id} is a knowledge provider of {offers}"))
        };
        let docs = row(&format!("{prefix}_docs"));
        assert_eq!(docs["overlays"], json!([]), "{docs}");
        assert_eq!(docs["reads"], true, "{docs}");
        assert_eq!(docs["help"], "Three pages that never change.", "{docs}");
        let handbook = row(&format!("{prefix}_handbook"));
        assert_eq!(handbook["overlays"], json!(["team"]), "{handbook}");
        assert_eq!(handbook["reads"], false, "{handbook}");
        // A search through the host: the pages that say the query's words, best first.
        let (found, _) = ask(
            &link,
            2,
            "kb/test",
            json!({"role": "provider", "provider": format!("{prefix}_docs"), "query": "paddle canoe"}),
        )
        .expect("searched");
        assert_eq!(found["ok"], true, "{found}");
        let references: Vec<&str> = found["hits"]
            .as_array()
            .expect("hits")
            .iter()
            .filter_map(|hit| hit["reference"].as_str())
            .collect();
        assert_eq!(references, ["docs/canoes", "docs/rivers"], "{found}");
        assert_eq!(found["hits"][0]["score"], 1.0, "{found}");
        assert_eq!(found["hits"][0]["title"], "Canoes", "{found}");
        // A read, and a provider that does not read.
        let (read, _) = ask(
            &link,
            3,
            "kb/test",
            json!({"role": "provider", "provider": format!("{prefix}_docs"), "reference": "docs/bread"}),
        )
        .expect("read");
        assert_eq!(read["ok"], true, "{read}");
        assert_eq!(read["title"], "Bread", "{read}");
        assert!(
            read["text"]
                .as_str()
                .is_some_and(|text| text.starts_with("Bread rises")),
            "{read}"
        );
        let (refused, _) = ask(
            &link,
            4,
            "kb/test",
            json!({"role": "provider", "provider": format!("{prefix}_handbook"), "reference": "handbook/index"}),
        )
        .expect("answered");
        assert_eq!(refused["ok"], false, "{refused}");
        // The provider tied to `team` is told the overlay it covers.
        let (tied, _) = ask(
            &link,
            5,
            "kb/test",
            json!({"role": "provider", "provider": format!("{prefix}_handbook"), "query": "x"}),
        )
        .expect("searched");
        assert_eq!(tied["hits"][0]["text"], "asked for team", "{tied}");
        drop(link);
        hosted.stop();
    }

    /// `config/layers` as `canoa control` answers it over `config`: the host running in this process has read what its libraries
    /// contribute into the process, so the layers include theirs, and a ready daemon's.
    fn layers_of(config: &Path) -> Value {
        use std::sync::Mutex;

        use canoa_host::cli::{self, Cli, Front, Program};

        struct Printed(Mutex<Vec<String>>);
        impl Front for Printed {
            fn print(&self, line: &str) -> std::io::Result<()> {
                self.0.lock().expect("not poisoned").push(line.to_owned());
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
            fn program(&self) -> std::io::Result<Program> {
                Ok(Program::new(PathBuf::from("canoa"), Vec::new()))
            }
            fn home(&self) -> Option<PathBuf> {
                None
            }
            fn holder(&self) -> &str {
                "a test"
            }
            fn ask(&self, _prompt: &str, _secret: bool) -> std::io::Result<Option<String>> {
                Ok(None)
            }
        }
        let request =
            json!({"jsonrpc": "2.0", "id": 7, "method": "config/layers", "params": {}}).to_string();
        let front = Printed(Mutex::new(Vec::new()));
        let config = config.to_string_lossy().into_owned();
        let cli = Cli::try_parse_from(["canoa", "control", "--config", &config, &request])
            .expect("parses");
        cli::run(cli, &front).expect("answered");
        let lines = front.0.lock().expect("not poisoned");
        let answer: Value = serde_json::from_str(lines.last().expect("an answer")).expect("JSON");
        answer["result"].clone()
    }
}

#[cfg(canoa_test_python)]
mod python {
    use std::path::PathBuf;
    use std::process::Command;

    use super::with_source::{
        build_source, check, check_account_maker, check_beacon, check_knowledge, check_mail,
        check_peers, check_reach, check_usage, checkout, config, extras, list, python_program,
        repository, usage_config,
    };

    const PROBE: &str = "import sys; print(sys.executable); print(sys.base_prefix)";

    /// The interpreter's prefix, and the Guatiao Python source built for it.
    fn python_source() -> (PathBuf, PathBuf) {
        let named = env!("CANOA_TEST_PYTHON");
        let output = Command::new(named)
            .args(["-I", "-c", PROBE])
            .output()
            .unwrap_or_else(|error| panic!("CANOA_TEST_PYTHON={named} does not run: {error}"));
        assert!(output.status.success(), "CANOA_TEST_PYTHON={named} failed");
        let text = String::from_utf8(output.stdout).expect("UTF-8");
        let mut lines = text.lines();
        let executable = lines.next().expect("an executable").to_owned();
        let prefix = PathBuf::from(lines.next().expect("a prefix"));
        let source = build_source(
            "guatiao-source-py",
            "guatiao_source_py",
            &[("PYO3_PYTHON", executable)],
        );
        (source, prefix)
    }

    /// The source's settings for the reach probe, with the folders of `more_paths` on `sys.path` beside the SDK's.
    fn reach_settings(prefix: PathBuf, more_paths: &[PathBuf]) -> String {
        let examples = repository().join("examples/providers/python");
        let mut paths = vec![
            checkout("guatiao").join("bindings/python/guatiao/src"),
            repository().join("bindings/python/canoa-sdk/src"),
        ];
        paths.extend_from_slice(more_paths);
        format!(
            "dirs = {}\npaths = {}\nimport_dirs = {}\n",
            list(&[examples.join("reach_probe"), examples.join("extension")]),
            list(&paths),
            list(&[prefix]),
        )
    }

    #[test]
    fn a_python_provider_reaches_programs_files_and_the_network_through_the_hosts_reach_with_no_extra_package()
     {
        let (source, prefix) = python_source();
        check_reach(
            &source,
            &reach_settings(prefix, &[]),
            "notes_extension_notes",
            "reach_raw",
            "no environment no-such-environment",
            &python_program(),
        );
    }

    #[test]
    fn a_python_provider_finds_the_providers_of_the_hosts_own_libraries_through_its_host() {
        let (source, prefix) = python_source();
        let examples = repository().join("examples/providers/python");
        let paths = [
            checkout("guatiao").join("bindings/python/guatiao/src"),
            repository().join("bindings/python/canoa-sdk/src"),
        ];
        let settings = format!(
            "dirs = {}\npaths = {}\nimport_dirs = {}\n",
            list(&[examples.join("peer_probe"), examples.join("extension")]),
            list(&paths),
            list(&[prefix]),
        );
        check_peers(&source, &settings, "peer_probe");
    }

    #[test]
    #[ignore = "needs hostctl, pathapi and syshttp installed by pip from a package index (network), into a folder the test makes"]
    fn a_python_provider_reaches_programs_files_and_the_network_through_host_env_and_http() {
        let (source, prefix) = python_source();
        let named = env!("CANOA_TEST_PYTHON");
        let packages = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("reach-packages");
        let _ = std::fs::remove_dir_all(&packages);
        let installed = Command::new(named)
            .args(["-m", "pip", "install", "--quiet", "--target"])
            .arg(&packages)
            .args(extras(&["host", "http"]))
            .output()
            .expect("pip runs");
        assert!(
            installed.status.success(),
            "the SDK's extras did not install:\n{}",
            String::from_utf8_lossy(&installed.stderr)
        );
        check_reach(
            &source,
            &reach_settings(prefix, &[packages]),
            "notes_extension_notes",
            "reach_probe",
            "no environment no-such-environment",
            &python_program(),
        );
    }

    #[test]
    fn a_library_of_providers_written_with_the_python_sdk_is_offered_and_its_sources_answer_a_catalog()
     {
        let named = env!("CANOA_TEST_PYTHON");
        let output = Command::new(named)
            .args(["-I", "-c", PROBE])
            .output()
            .unwrap_or_else(|error| panic!("CANOA_TEST_PYTHON={named} does not run: {error}"));
        assert!(output.status.success(), "CANOA_TEST_PYTHON={named} failed");
        let text = String::from_utf8(output.stdout).expect("UTF-8");
        let mut lines = text.lines();
        let executable = lines.next().expect("an executable").to_owned();
        let prefix = PathBuf::from(lines.next().expect("a prefix"));
        let source = build_source(
            "guatiao-source-py",
            "guatiao_source_py",
            &[("PYO3_PYTHON", executable)],
        );
        let examples = repository().join("examples/providers/python");
        let settings = format!(
            "dirs = {}\npaths = {}\nimport_dirs = {}\n",
            list(&[
                examples.join("vendor"),
                examples.join("extension"),
                examples.join("region")
            ]),
            list(&[
                checkout("guatiao").join("bindings/python/guatiao/src"),
                repository().join("bindings/python/canoa-sdk/src"),
            ]),
            list(&[prefix]),
        );
        check(config(&source, "notes_extension_notes", &settings));
    }

    #[test]
    fn an_account_maker_written_in_python_and_named_by_an_extension_is_offered_to_codex_and_runs_it()
     {
        let named = env!("CANOA_TEST_PYTHON");
        let output = Command::new(named)
            .args(["-I", "-c", PROBE])
            .output()
            .unwrap_or_else(|error| panic!("CANOA_TEST_PYTHON={named} does not run: {error}"));
        assert!(output.status.success(), "CANOA_TEST_PYTHON={named} failed");
        let text = String::from_utf8(output.stdout).expect("UTF-8");
        let mut lines = text.lines();
        let executable = lines.next().expect("an executable").to_owned();
        let prefix = PathBuf::from(lines.next().expect("a prefix"));
        let source = build_source(
            "guatiao-source-py",
            "guatiao_source_py",
            &[("PYO3_PYTHON", executable)],
        );
        let examples = repository().join("examples/providers/python");
        let settings = format!(
            "dirs = {}\npaths = {}\nimport_dirs = {}\n",
            list(&[examples.join("gateway")]),
            list(&[
                checkout("guatiao").join("bindings/python/guatiao/src"),
                repository().join("bindings/python/canoa-sdk/src"),
            ]),
            list(&[prefix]),
        );
        check_account_maker(&source, &settings);
    }

    #[test]
    fn a_mail_backend_written_in_python_is_offered_to_canoa_mail_and_called_through_the_sdk() {
        let (source, prefix) = python_source();
        let examples = repository().join("examples/providers/python");
        let settings = format!(
            "dirs = {}\npaths = {}\nimport_dirs = {}\n",
            list(&[
                examples.join("mail_backend"),
                examples.join("mail_consumer"),
                examples.join("extension")
            ]),
            list(&[
                checkout("guatiao").join("bindings/python/guatiao/src"),
                repository().join("bindings/python/canoa-sdk/src"),
                repository().join("extensions/canoa-mail/bindings/python/canoa-mail-sdk/src"),
            ]),
            list(&[prefix]),
        );
        check_mail(
            &source,
            &settings,
            "notes_extension_notes",
            "mail_consumer",
            "standin",
            "Stand-in mail",
        );
    }

    #[test]
    fn a_knowledge_provider_written_in_python_is_listed_searched_and_read_through_the_host() {
        let (source, prefix) = python_source();
        let examples = repository().join("examples/providers/python");
        let settings = format!(
            "dirs = {}\npaths = {}\nimport_dirs = {}\n",
            list(&[examples.join("knowledge"), examples.join("extension")]),
            list(&[
                checkout("guatiao").join("bindings/python/guatiao/src"),
                repository().join("bindings/python/canoa-sdk/src"),
            ]),
            list(&[prefix]),
        );
        check_knowledge(&source, &settings, "py");
    }

    #[test]
    fn a_usage_reader_written_with_the_python_sdk_reads_an_agents_quota_for_the_host() {
        let named = env!("CANOA_TEST_PYTHON");
        let output = Command::new(named)
            .args(["-I", "-c", PROBE])
            .output()
            .unwrap_or_else(|error| panic!("CANOA_TEST_PYTHON={named} does not run: {error}"));
        assert!(output.status.success(), "CANOA_TEST_PYTHON={named} failed");
        let text = String::from_utf8(output.stdout).expect("UTF-8");
        let mut lines = text.lines();
        let executable = lines.next().expect("an executable").to_owned();
        let prefix = PathBuf::from(lines.next().expect("a prefix"));
        let source = build_source(
            "guatiao-source-py",
            "guatiao_source_py",
            &[("PYO3_PYTHON", executable)],
        );
        let examples = repository().join("examples/providers/python");
        let settings = format!(
            "dirs = {}\npaths = {}\nimport_dirs = {}\n",
            list(&[examples.join("usage"), examples.join("extension")]),
            list(&[
                checkout("guatiao").join("bindings/python/guatiao/src"),
                repository().join("bindings/python/canoa-sdk/src"),
            ]),
            list(&[prefix]),
        );
        check_usage(usage_config(&source, "notes_extension_notes", &settings));
    }
    #[test]
    fn an_extension_written_with_the_python_sdk_contributes_a_variable_and_keeps_a_daemon() {
        let (source, prefix) = python_source();
        let examples = repository().join("examples/providers/python");
        let settings = format!(
            "dirs = {}
paths = {}
import_dirs = {}
",
            list(&[examples.join("beacon")]),
            list(&[
                checkout("guatiao").join("bindings/python/guatiao/src"),
                repository().join("bindings/python/canoa-sdk/src"),
            ]),
            list(&[prefix]),
        );
        check_beacon(&source, &settings, "beacon_ext_beacon");
    }

    /// A package of Python: `notes_reload.py` adds a Store type whose id is made of two values, one from `inner_values.py` in its own
    /// folder and one from `shared_values.py` in `shared`, a folder the source puts on `sys.path` for every library.
    fn reload_package(folder: &std::path::Path, shared: &std::path::Path, edition: &str) {
        std::fs::create_dir_all(folder).expect("a folder");
        std::fs::create_dir_all(shared).expect("a folder");
        std::fs::write(
            folder.join("notes_reload.guatiao"),
            "type = \"python\"\nmodule = \"notes_reload\"\nkinds = [\"store_extension\"]\npaths = [\".\"]\n",
        )
        .expect("the manifest");
        std::fs::write(
            folder.join("inner_values.py"),
            format!("NAME = \"inner{edition}\"\n"),
        )
        .expect("the helper");
        std::fs::write(
            shared.join("shared_values.py"),
            format!("NAME = \"shared{edition}\"\n"),
        )
        .expect("the shared helper");
        std::fs::write(
            folder.join("notes_reload.py"),
            format!(
                "from canoa_sdk import ExtensionType, StoreExtension\n\
                 import inner_values\n\
                 import shared_values\n\n\
                 __version__ = \"1.0.0\"\n__all__ = [\"Notes\"]\n\n\n\
                 class Notes(StoreExtension):\n    title = \"Notes {edition}\"\n    publisher = \"Example publisher\"\n    \
                 types = [ExtensionType(inner_values.NAME + shared_values.NAME, \"Notes\", icon=\"extension\")]\n"
            ),
        )
        .expect("the module");
    }

    /// The title and type id of what the host lists of the extension `reload`.
    fn reload_listed(link: &canoa_host::Link, id: u64) -> Vec<(String, String)> {
        let (types, _) = crate::linked::ask(link, id, "store/extensions", serde_json::json!({}))
            .expect("the types");
        types["types"]
            .as_array()
            .expect("types")
            .iter()
            .filter(|each| each["extension"] == "reload")
            .map(|each| {
                (
                    each["extension_title"]
                        .as_str()
                        .unwrap_or_default()
                        .to_owned(),
                    each["id"].as_str().unwrap_or_default().to_owned(),
                )
            })
            .collect()
    }

    #[test]
    fn a_python_package_that_changed_is_loaded_again_with_its_own_modules_and_the_modules_from_elsewhere_stay()
     {
        let (source, prefix) = python_source();
        let base = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("python-reload");
        let _ = std::fs::remove_dir_all(&base);
        let (folder, shared) = (base.join("notes_reload"), base.join("shared"));
        reload_package(&folder, &shared, "one");
        let settings = format!(
            "dirs = {}\npaths = {}\nimport_dirs = {}\n",
            list(std::slice::from_ref(&folder)),
            list(&[
                checkout("guatiao").join("bindings/python/guatiao/src"),
                repository().join("bindings/python/canoa-sdk/src"),
                shared.clone(),
            ]),
            list(&[prefix]),
        );
        let agent = crate::support::example("stdio_agent", false);
        let config = format!(
            "[host.agents.Probe]\nprogram = {}\nargs = [\"--scripted\"]\n\n\
             [host.extensions.reload]\nsource = {}\nprovider = \"notes_reload_notes\"\n\
             [host.extensions.reload.source_settings]\n{settings}\n",
            crate::support::quoted(&agent.to_string_lossy()),
            crate::support::quoted(&source.to_string_lossy()),
        );
        let _alone = crate::one_host_at_a_time();
        let hosted = crate::linked::Hosted::start_with_setup(|_| config, &[]);
        let link = hosted.local.open("@control").expect("a link");
        assert_eq!(
            reload_listed(&link, 1),
            [("Notes one".to_owned(), "inneronesharedone".to_owned())]
        );

        // Every file changes; the next generation loads the package again.
        reload_package(&folder, &shared, "two");
        let (switched, _) = crate::linked::ask(
            &link,
            2,
            "providers/switch",
            serde_json::json!({"kind": "store_extension", "id": "none_of_these", "off": false}),
        )
        .expect("switched");
        assert_eq!(switched["restart"], false, "{switched}");
        assert_eq!(switched["generation"], 2, "{switched}");
        let listed = reload_listed(&link, 3);
        // The package's own modules, those under its manifest's `paths`, are imported afresh. A module the interpreter holds from a
        // folder the source shares with every library is the one already imported.
        assert_eq!(
            listed,
            [("Notes two".to_owned(), "innertwosharedone".to_owned())],
            "{listed:?}"
        );
        drop(link);
        hosted.stop();
    }
}

#[cfg(canoa_test_js)]
mod javascript {
    use super::with_source::{
        build_source, check, check_account_route, check_beacon, check_egress, check_knowledge,
        check_mail, check_peers, check_reach, check_secret, check_usage, config, list, repository,
        shell_program, usage_config,
    };

    /// A JavaScript catalog generator reaches a program, a folder and the network through the host, by `host()`, `env()` and `http` or on
    /// the `host_reach` its slot is handed, and a place the host lacks is the SDK's `UnknownPlaceError`.
    fn reach(source_id: &str) {
        let source = build_source("guatiao-source-js", "guatiao_source_js", &[]);
        let examples = repository().join("examples/providers/js");
        let settings = format!(
            "dirs = {}\n",
            list(&[examples.join("reach_probe"), examples.join("extension")]),
        );
        check_reach(
            &source,
            &settings,
            "notes_extension_notes",
            source_id,
            "no environment no-such-environment",
            &shell_program(),
        );
    }

    #[test]
    fn a_javascript_provider_reaches_programs_files_and_the_network_through_host_env_and_http() {
        reach("reach_probe");
    }

    #[test]
    fn a_javascript_provider_reaches_programs_files_and_the_network_on_the_reach_its_slot_is_handed()
     {
        reach("reach_raw");
    }

    #[test]
    fn a_library_of_providers_written_with_the_javascript_sdk_is_offered_and_its_sources_answer_a_catalog()
     {
        let source = build_source("guatiao-source-js", "guatiao_source_js", &[]);
        let examples = repository().join("examples/providers/js");
        let settings = format!(
            "dirs = {}\n",
            list(&[
                examples.join("vendor"),
                examples.join("extension"),
                examples.join("region")
            ]),
        );
        check(config(&source, "notes_extension_notes", &settings));
    }

    #[test]
    fn a_mail_backend_written_in_javascript_is_offered_to_canoa_mail_and_called_through_the_sdk() {
        let source = build_source("guatiao-source-js", "guatiao_source_js", &[]);
        let examples = repository().join("examples/providers/js");
        // The kinds canoa-mail defines are not the host's own: the source is told where they are described.
        let settings = format!(
            "dirs = {}\nkinds = {}\n",
            list(&[
                examples.join("mail_backend"),
                examples.join("mail_consumer"),
                examples.join("extension")
            ]),
            list(&[repository().join("extensions/canoa-mail/include/canoa-mail.kinds.json")]),
        );
        check_mail(
            &source,
            &settings,
            "notes_extension_notes",
            "mail_consumer_js",
            "standin_js",
            "Stand-in mail (JavaScript)",
        );
    }

    #[test]
    fn a_knowledge_provider_written_in_javascript_is_listed_searched_and_read_through_the_host() {
        let source = build_source("guatiao-source-js", "guatiao_source_js", &[]);
        let examples = repository().join("examples/providers/js");
        let settings = format!(
            "dirs = {}\n",
            list(&[examples.join("knowledge"), examples.join("extension")]),
        );
        check_knowledge(&source, &settings, "js");
    }

    #[test]
    fn a_javascript_provider_finds_the_providers_of_the_hosts_own_libraries_through_its_host() {
        let source = build_source("guatiao-source-js", "guatiao_source_js", &[]);
        let examples = repository().join("examples/providers/js");
        let settings = format!(
            "dirs = {}\n",
            list(&[examples.join("peer_probe"), examples.join("extension")]),
        );
        check_peers(&source, &settings, "peer_probe_js");
    }

    #[test]
    fn an_account_provider_written_in_javascript_reaches_the_network_by_the_route_of_its_account() {
        let source = build_source("guatiao-source-js", "guatiao_source_js", &[]);
        let examples = repository().join("examples/providers/js");
        let settings = format!("dirs = {}\n", list(&[examples.join("account")]));
        check_account_route(&source, &settings, "loopback_gateway_accounts");
    }

    #[test]
    fn an_account_provider_written_in_javascript_is_given_the_egress_of_its_scope_and_one_the_person_shared()
     {
        let source = build_source("guatiao-source-js", "guatiao_source_js", &[]);
        let examples = repository().join("examples/providers/js");
        let settings = format!(
            "dirs = {}
",
            list(&[examples.join("egress_probe")])
        );
        check_egress(&source, &settings, "egress_probe_accounts");
    }

    #[test]
    fn an_account_provider_written_in_javascript_is_given_the_secrets_its_settings_name_and_the_ones_shared_with_it()
     {
        let source = build_source("guatiao-source-js", "guatiao_source_js", &[]);
        let examples = repository().join("examples/providers/js");
        let settings = format!(
            "dirs = {}
",
            list(&[examples.join("secret_probe")])
        );
        check_secret(&source, &settings, "secret_probe_accounts");
    }

    #[test]
    fn a_usage_reader_written_with_the_javascript_sdk_reads_an_agents_quota_for_the_host() {
        let source = build_source("guatiao-source-js", "guatiao_source_js", &[]);
        let examples = repository().join("examples/providers/js");
        let settings = format!(
            "dirs = {}\n",
            list(&[examples.join("usage"), examples.join("extension")]),
        );
        check_usage(usage_config(&source, "notes_extension_notes", &settings));
    }
    #[test]
    fn an_extension_written_with_the_javascript_sdk_contributes_a_variable_and_keeps_a_daemon() {
        let source = build_source("guatiao-source-js", "guatiao_source_js", &[]);
        let examples = repository().join("examples/providers/js");
        let settings = format!(
            "dirs = {}
",
            list(&[examples.join("beacon")])
        );
        check_beacon(&source, &settings, "beacon_ext_beacon");
    }
}

/// A provider written in TypeScript: the host strips its types and the QuickJS source it carries loads the result as any other library.
#[cfg(canoa_test_js)]
mod typescript {
    use std::path::{Path, PathBuf};

    use serde_json::{Value, json};

    use super::with_source::{config, list, repository};
    use crate::linked::{Hosted, ask};

    /// What the host lists as agents when its extension entry reads the libraries in `dirs`, through the source it carries.
    fn agents(dirs: &[PathBuf]) -> Value {
        let settings = format!(
            "dirs = {}
",
            list(dirs)
        );
        let _alone = crate::one_host_at_a_time();
        let hosted = Hosted::start_with_setup(
            |_| config(Path::new("bundled:js"), "notes_extension_notes", &settings),
            &[],
        );
        let link = hosted.local.open("@control").expect("a link");
        let (listed, _) = ask(&link, 1, "providers/list", json!({})).expect("the agents");
        drop(link);
        hosted.stop();
        listed
    }

    fn agent<'a>(listed: &'a Value, id: &str) -> Option<&'a Value> {
        listed["providers"]
            .as_array()
            .expect("rows")
            .iter()
            .find(|row| row["id"] == id)
    }

    #[test]
    fn a_vendor_written_in_typescript_is_offered_as_an_agent() {
        let examples = repository().join("examples/providers/js");
        let listed = agents(&[examples.join("vendor_ts"), examples.join("extension")]);
        let quill = agent(&listed, "quill-ts")
            .unwrap_or_else(|| panic!("the TypeScript vendor's agent is listed: {listed}"));
        assert_eq!(quill["title"], "Quill TS");
        assert_eq!(quill["program"], "Quill Agent");
        assert_eq!(quill["vendor"], "quill-labs");
        assert_eq!(
            quill["standards"],
            json!([{"id": "quill-key", "title": "Quill API key"}])
        );
        // `modes<Mode<'ask' | 'code'>>(...)` ran: the types around the call were removed and the call was not.
        assert_eq!(
            quill["modes"],
            json!([{"id": "ask", "title": "Ask"}, {"id": "code", "title": "Code"}])
        );
    }

    #[test]
    fn a_vendor_that_uses_syntax_that_is_not_erasable_is_not_offered() {
        let examples = repository().join("examples/providers/js");
        let folder = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("ts_refused");
        let _ = std::fs::remove_dir_all(&folder);
        let library = folder.join("vendor_ts");
        std::fs::create_dir_all(&library).expect("a folder");
        let source = examples.join("vendor_ts/quill_ts.ts");
        let text = std::fs::read_to_string(&source).expect("the example");
        std::fs::write(
            library.join("quill_ts.ts"),
            format!(
                "{text}
enum Mode {{ Ask }}
"
            ),
        )
        .expect("the module");
        let sdk = repository().join("bindings/js/canoa-sdk/src");
        std::fs::write(
            library.join("quill_ts.guatiao"),
            format!(
                "type = \"js\"
name = \"quill_vendor_ts\"
version = \"1.0.0\"
main = \"quill_ts.ts\"
kinds = [\"agent_vendor\"]
paths = [\".\", {}]
",
                crate::support::quoted(&sdk.to_string_lossy())
            ),
        )
        .expect("the manifest");
        let listed = agents(&[library, examples.join("extension")]);
        assert!(
            agent(&listed, "quill-ts").is_none(),
            "a file with an enum is refused, so its agent is not listed: {listed}"
        );
        // The library beside it is not affected.
        let listed = agents(&[examples.join("vendor"), examples.join("extension")]);
        assert!(agent(&listed, "quill").is_some(), "{listed}");
    }

    #[test]
    fn a_javascript_vendor_still_loads_unchanged() {
        let examples = repository().join("examples/providers/js");
        let listed = agents(&[examples.join("vendor"), examples.join("extension")]);
        let quill = agent(&listed, "quill")
            .unwrap_or_else(|| panic!("the JavaScript vendor's agent is listed: {listed}"));
        assert_eq!(quill["title"], "Quill");
        assert_eq!(quill["origin"], "examples");
    }
}
