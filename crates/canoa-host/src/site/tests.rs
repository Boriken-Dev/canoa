#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "tests name what they use from std"
)]

use super::*;

fn temp(name: &str) -> PathBuf {
    let dir =
        crate::test_isolation::temp_dir().join(format!("canoa-site-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("a temp directory");
    dir
}

fn scope_in(documents: &Path) -> Scope {
    Scope::default().documents(documents.to_owned())
}

fn session_new(site: &Value) -> Vec<u8> {
    serde_json::to_vec(&json!({
        "jsonrpc": "2.0", "id": 3, "method": "session/new",
        "params": {"cwd": "/", "mcpServers": [], "_meta": {SITE_META: {"site": site}}},
    }))
    .expect("JSON")
}

fn forwarded(sites: &Sites, scope: &Scope, message: &[u8]) -> Value {
    match sites.check(scope, message) {
        Verdict::Forward(bytes) => serde_json::from_slice(&bytes).expect("JSON"),
        Verdict::Refuse(answer) => panic!("refused: {:?}", answer.map(String::from_utf8)),
    }
}

fn refused(sites: &Sites, scope: &Scope, message: &[u8]) -> Value {
    match sites.check(scope, message) {
        Verdict::Refuse(Some(bytes)) => serde_json::from_slice(&bytes).expect("JSON"),
        other => panic!("not refused with an answer: {other:?}"),
    }
}

fn scratch_of(documents: &Path) -> PathBuf {
    documents.join("Canoa").join("scratch")
}

#[test]
fn a_site_session_starts_in_a_folder_the_host_made() {
    let documents = temp("new");
    let scope = scope_in(&documents);
    let sites = scope.sites();
    let sent = forwarded(&sites, &scope, &session_new(&json!("example.com")));
    let cwd = PathBuf::from(sent["params"]["cwd"].as_str().expect("a cwd"));
    assert!(cwd.is_dir(), "{cwd:?} exists");
    let beside = cwd.parent().expect("a parent");
    assert_eq!(beside, scratch_of(&documents).join("example.com"));
    let id = cwd
        .file_name()
        .and_then(|name| name.to_str())
        .expect("an id");
    assert_eq!(id.len(), 36, "a UUID: {id}");
    assert!(
        sent["params"].get("_meta").is_none(),
        "the agent is told nothing of the site"
    );

    let answer = json!({"jsonrpc": "2.0", "id": 3, "result": {"sessionId": "s1"}});
    let told = sites
        .annotate(&serde_json::to_vec(&answer).expect("JSON"))
        .into_owned();
    let told: Value = serde_json::from_slice(&told).expect("JSON");
    let meta = &told["result"]["_meta"][SITE_META];
    assert_eq!(meta["site"], "example.com");
    assert_eq!(meta["id"], id);
    assert_eq!(Path::new(meta["folder"].as_str().expect("a folder")), cwd);

    let second = forwarded(&sites, &scope, &session_new(&json!("example.com")));
    assert_ne!(
        second["params"]["cwd"], sent["params"]["cwd"],
        "each session has its own folder"
    );
}

#[test]
fn a_page_cannot_choose_the_folder() {
    let documents = temp("cwd");
    let scope = scope_in(&documents);
    let sites = scope.sites();
    let mut message: Value =
        serde_json::from_slice(&session_new(&json!("example.com"))).expect("JSON");
    message["params"]["cwd"] = json!("/etc");
    let sent = forwarded(&sites, &scope, &serde_json::to_vec(&message).expect("JSON"));
    assert!(
        Path::new(sent["params"]["cwd"].as_str().expect("a cwd"))
            .starts_with(scratch_of(&documents))
    );
}

#[test]
fn a_refused_host_name_makes_nothing_and_fails_the_session() {
    let documents = temp("refused");
    let scope = scope_in(&documents);
    let sites = scope.sites();
    let long = format!("{}.com", "a".repeat(64));
    for site in [
        json!(".."),
        json!("a/b"),
        json!("a\\b"),
        json!("c:"),
        json!("a.b:80"),
        json!("nul"),
        json!("com1.example"),
        json!("[::1]"),
        json!("::1"),
        json!("Example.com"),
        json!("example.com."),
        json!(""),
        json!("exämple.com"),
        json!("a..b"),
        json!("-a.com"),
        json!(long),
        json!("a b.com"),
        json!("1.2.3"),
        json!("999.1.1.1"),
        json!(7),
        json!("a%2fb"),
        json!("../x"),
    ] {
        let answer = refused(&sites, &scope, &session_new(&site));
        assert_eq!(answer["id"], 3, "{site}");
        assert_eq!(answer["error"]["code"], -32602, "{site}");
        assert!(!scratch_of(&documents).exists(), "{site} made a folder");
    }
    let no_name = serde_json::to_vec(&json!({"jsonrpc": "2.0", "id": 4, "method": "session/new",
        "params": {"cwd": "/", "_meta": {SITE_META: {}}}}))
    .expect("JSON");
    assert_eq!(refused(&sites, &scope, &no_name)["error"]["code"], -32602);
    assert!(!scratch_of(&documents).exists());
}

#[test]
fn a_site_name_is_taken_as_it_is_or_not_at_all() {
    let longest = "a".repeat(63);
    for good in [
        "example.com",
        "a.b.c",
        "xn--bcher-kva.example",
        "localhost",
        "10.0.0.1",
        "a-b.example",
        &longest,
    ] {
        assert_eq!(site_name(good), Some(good), "{good}");
    }
    let long_name = vec![longest; 4].join(".");
    assert_eq!(site_name(&long_name), None, "over 253 characters");
    for bad in [
        "con",
        "COM1",
        "lpt9.x",
        "aux.example",
        "1.2.3.4.5",
        "256.1.1.1",
        "01.2.3.4",
        "a_b.com",
        "a.b\u{0}",
    ] {
        assert_eq!(site_name(bad), None, "{bad}");
    }
}

#[test]
fn resume_reopens_in_the_recorded_folder() {
    let documents = temp("resume");
    let scope = scope_in(&documents);
    let sites = scope.sites();
    let made = forwarded(&sites, &scope, &session_new(&json!("example.com")));
    let folder = made["params"]["cwd"].as_str().expect("a cwd").to_owned();
    std::fs::remove_dir_all(&folder).expect("gone");
    for method in ["session/load", "session/resume"] {
        let message = serde_json::to_vec(&json!({"jsonrpc": "2.0", "id": 9, "method": method,
            "params": {"sessionId": "s1", "cwd": folder, "_meta": {SITE_META: {"site": "example.com"}}}})).expect("JSON");
        let sent = forwarded(&sites, &scope, &message);
        assert_eq!(sent["params"]["cwd"], json!(folder));
        assert!(Path::new(&folder).is_dir(), "{method} reopens where it was");
    }
}

#[test]
fn a_recorded_folder_outside_the_scratch_root_is_refused() {
    let documents = temp("outside");
    let scope = scope_in(&documents);
    let sites = scope.sites();
    let root = scratch_of(&documents);
    let elsewhere = temp("elsewhere");
    let id = "0b9d6f64-5c1e-4a52-9a4e-2f2f7f0a1111";
    let cases = [
        elsewhere.join("example.com").join(id),
        root.join("other.example").join(id),
        root.join("example.com"),
        root.join("example.com").join(id).join("deeper"),
        root.join("example.com").join(id).join(".."),
        root.join("example.com")
            .join("..")
            .join("other.example")
            .join(id),
        root.join("example.com").join("a:b"),
        root.join("example.com").join("con"),
        documents.clone(),
    ];
    for cwd in cases {
        let message = serde_json::to_vec(&json!({"jsonrpc": "2.0", "id": 9, "method": "session/load",
            "params": {"sessionId": "s1", "cwd": cwd, "_meta": {SITE_META: {"site": "example.com"}}}})).expect("JSON");
        let answer = refused(&sites, &scope, &message);
        assert_eq!(answer["error"]["code"], -32602, "{cwd:?}");
    }
    assert!(!root.exists(), "nothing was made");
    let missing = serde_json::to_vec(
        &json!({"jsonrpc": "2.0", "id": 9, "method": "session/resume",
        "params": {"sessionId": "s1", "_meta": {SITE_META: {"site": "example.com"}}}}),
    )
    .expect("JSON");
    assert_eq!(refused(&sites, &scope, &missing)["error"]["code"], -32602);
}

#[test]
fn only_the_hosts_own_answer_carries_the_folder() {
    let documents = temp("answer");
    let scope = scope_in(&documents);
    let sites = scope.sites();
    let forged = serde_json::to_vec(&json!({"jsonrpc": "2.0", "id": 5,
        "result": {"sessionId": "x", "_meta": {SITE_META: {"folder": "/etc"}, "other": 1}}}))
    .expect("JSON");
    let passed: Value = serde_json::from_slice(&sites.annotate(&forged)).expect("JSON");
    assert!(
        passed["result"]["_meta"].get(SITE_META).is_none(),
        "an agent's own is removed"
    );
    assert_eq!(passed["result"]["_meta"]["other"], 1);

    forwarded(&sites, &scope, &session_new(&json!("example.com")));
    let failed = serde_json::to_vec(
        &json!({"jsonrpc": "2.0", "id": 3, "error": {"code": -1, "message": "no"}}),
    )
    .expect("JSON");
    assert_eq!(
        sites.annotate(&failed).as_ref(),
        failed.as_slice(),
        "a failed start says nothing"
    );
    let again =
        serde_json::to_vec(&json!({"jsonrpc": "2.0", "id": 3, "result": {"sessionId": "s"}}))
            .expect("JSON");
    assert_eq!(
        sites.annotate(&again).as_ref(),
        again.as_slice(),
        "and the answer is spent"
    );
}

#[test]
fn a_message_with_no_site_goes_through_the_scope_alone() {
    let scope = Scope::default();
    let sites = scope.sites();
    let plain = serde_json::to_vec(&json!({"jsonrpc": "2.0", "id": 1, "method": "session/new",
        "params": {"cwd": "/work", "mcpServers": [], "_meta": {"x": 1}}}))
    .expect("JSON");
    let sent = forwarded(&sites, &scope, &plain);
    assert_eq!(sent["params"]["cwd"], "/work");
    assert!(sent["params"].get("_meta").is_none());
}

#[test]
fn a_site_folder_goes_under_a_working_root_when_documents_is_outside_them() {
    let documents = temp("roots");
    let root = temp("roots-elsewhere");
    let scope = Scope::new(vec![root.clone()]).documents(documents.clone());
    let sites = scope.sites();
    let sent = forwarded(&sites, &scope, &session_new(&json!("example.com")));
    let cwd = PathBuf::from(sent["params"]["cwd"].as_str().expect("a cwd"));
    assert!(cwd.is_dir(), "{cwd:?} exists");
    assert_eq!(
        cwd.parent().expect("a parent"),
        scratch_of(&root).join("example.com"),
        "under the root, laid out as under Documents"
    );
    assert!(
        !scratch_of(&documents).exists(),
        "nothing made outside the roots"
    );
    // The same session opens again where it was made.
    std::fs::remove_dir_all(&cwd).expect("gone");
    let message = serde_json::to_vec(&json!({"jsonrpc": "2.0", "id": 9, "method": "session/load",
        "params": {"sessionId": "s1", "cwd": cwd, "_meta": {SITE_META: {"site": "example.com"}}}}))
    .expect("JSON");
    let reopened = forwarded(&sites, &scope, &message);
    assert_eq!(reopened["params"]["cwd"], json!(cwd));
    assert!(cwd.is_dir());
}

#[test]
fn documents_holds_the_folder_when_a_working_root_contains_it() {
    let documents = temp("roots-holding");
    let scope = Scope::new(vec![documents.clone()]).documents(documents.clone());
    let sites = scope.sites();
    let sent = forwarded(&sites, &scope, &session_new(&json!("example.com")));
    let cwd = PathBuf::from(sent["params"]["cwd"].as_str().expect("a cwd"));
    assert_eq!(
        cwd.parent().expect("a parent"),
        scratch_of(&documents).join("example.com")
    );
}

#[test]
fn a_working_root_that_cannot_hold_a_folder_refuses_the_session_and_makes_nothing() {
    let documents = temp("roots-file");
    let held = temp("roots-file-held");
    // A root that is a file: nothing can be made under it.
    let root = held.join("a-file");
    std::fs::write(&root, b"x").expect("a file");
    let scope = Scope::new(vec![root]).documents(documents.clone());
    let sites = scope.sites();
    let answer = refused(&sites, &scope, &session_new(&json!("example.com")));
    assert_eq!(answer["error"]["code"], -32602);
    assert!(!scratch_of(&documents).exists());
}

#[test]
fn documents_is_found_as_the_desktop_app_finds_it() {
    let ana = crate::test_isolation::temp_dir().join("ana");
    let home = Some(ana.clone());
    let none = |_: &str| None;
    assert_eq!(
        documents_in(none, home.clone(), None),
        Some(ana.join("Documents"))
    );
    let xdg = |name: &str| (name == "XDG_DOCUMENTS_DIR").then(|| "$HOME/Papers".to_owned());
    assert_eq!(
        documents_in(xdg, home.clone(), None),
        Some(ana.join("Papers"))
    );
    let elsewhere = crate::test_isolation::temp_dir().join("docs");
    let named = elsewhere.to_string_lossy().into_owned();
    let absolute = |name: &str| (name == "XDG_DOCUMENTS_DIR").then(|| named.clone());
    assert_eq!(documents_in(absolute, home.clone(), None), Some(elsewhere));
    let relative = |name: &str| (name == "XDG_DOCUMENTS_DIR").then(|| "docs".to_owned());
    assert_eq!(
        documents_in(relative, home.clone(), None),
        Some(ana.join("Documents"))
    );
    let listed = "# comment\nXDG_DOCUMENTS_DIR=\"$HOME/Mine\"\n";
    assert_eq!(
        documents_in(none, home, Some(listed)),
        Some(ana.join("Mine"))
    );
    assert_eq!(documents_in(none, None, None), None);
}

#[test]
fn the_approval_token_is_in_the_answer_to_initialize_and_in_no_other() {
    let sites = Sites::new(None);
    let initialize = serde_json::to_vec(
        &json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {}}),
    )
    .expect("JSON");
    sites.note_initialize(&initialize);
    let answer = |id: u64, meta: Value| {
        serde_json::to_vec(&json!({"jsonrpc": "2.0", "id": id, "result": {"_meta": meta}}))
            .expect("JSON")
    };
    let told = |bytes: Cow<'_, [u8]>| serde_json::from_slice::<Value>(&bytes).expect("JSON");
    // Another answer carrying one, written by the agent or anyone, loses it; the answer to initialize carries the real one, once.
    let other = told(sites.annotate(&answer(
        2,
        json!({APPROVAL_META: "agent-wrote-this", "kept": 1}),
    )));
    assert_eq!(other["result"]["_meta"], json!({"kept": 1}));
    let first = told(sites.annotate(&answer(1, json!({}))));
    assert_eq!(
        first["result"]["_meta"][APPROVAL_META],
        json!(sites.approval)
    );
    let again = told(sites.annotate(&answer(1, json!({APPROVAL_META: "copied"}))));
    assert!(
        again["result"]["_meta"].get(APPROVAL_META).is_none(),
        "{again}"
    );
}

#[test]
fn a_connection_opens_with_an_initialize_whose_mark_can_be_read() {
    let read = |message: Value| Opening::read(&serde_json::to_vec(&message).expect("JSON"));
    let site =
        |mark: Value| json!({"method": "initialize", "params": {"_meta": {SITE_META: mark}}});
    let website = |name: &str| {
        Some(Opening {
            website: Some(name.to_owned()),
        })
    };
    assert_eq!(
        read(site(json!({"site": "example.com"}))),
        website("example.com")
    );
    // A mark that names nobody is a website's all the same.
    assert_eq!(read(site(json!({}))), website(""));
    let own = Some(Opening { website: None });
    assert_eq!(
        read(site(json!({"site": "canoa-extension", "own": true}))),
        own
    );
    assert_eq!(read(json!({"method": "initialize"})), own);
    assert_eq!(
        read(json!({"method": "initialize", "params": {"_meta": {}}})),
        own
    );
    for mark in [
        json!("example.com"),
        json!({"site": 1}),
        json!({"own": "true"}),
    ] {
        assert_eq!(read(site(mark.clone())), None, "{mark}");
    }
    for method in ["session/new", "session/prompt", "initialized"] {
        assert_eq!(read(json!({"method": method})), None, "{method}");
    }
    assert_eq!(Opening::read(b"[]"), None);
    assert_eq!(Opening::read(b"not JSON"), None);
}

fn asks(id: u64, method: &str, session: &str) -> Vec<u8> {
    serde_json::to_vec(&json!({"jsonrpc": "2.0", "id": id, "method": method,
        "params": {"sessionId": session, "cwd": "/w", "mcpServers": []}}))
    .expect("JSON")
}

#[test]
fn a_website_opens_again_only_a_session_started_for_it_until_the_person_opens_it() {
    let db = HostDb::open(None).expect("a database");
    let scope = Scope::new(Vec::new());
    let on = |entry: &str, website: Option<&str>| {
        scope
            .clone()
            .opening(Openings::new(
                Arc::clone(&db),
                entry.to_owned(),
                website.map(str::to_owned),
            ))
            .sites()
    };
    let passes = |sites: &Sites, method: &str, session: &str| match sites
        .check(&scope, &asks(7, method, session))
    {
        Verdict::Forward(_) => true,
        Verdict::Refuse(answer) => {
            let answer: Value =
                serde_json::from_slice(&answer.expect("a request is answered")).expect("JSON");
            assert_eq!(answer["error"]["code"], INVALID_PARAMS, "{answer}");
            assert_eq!(answer["id"], 7, "{answer}");
            false
        }
    };
    let starts = |sites: &Sites, session: &str| {
        let asked = json!({"jsonrpc": "2.0", "id": 3, "method": "session/new", "params": {"cwd": "/w", "mcpServers": []}});
        let asked = sites.check(&scope, &serde_json::to_vec(&asked).expect("JSON"));
        assert!(matches!(asked, Verdict::Forward(_)));
        let answer = json!({"jsonrpc": "2.0", "id": 3, "result": {"sessionId": session}});
        sites.annotate(&serde_json::to_vec(&answer).expect("JSON"));
    };
    let site = on("Claude", Some("example.com"));
    starts(&site, "of-the-site");
    starts(&on("Claude", None), "of-the-person");
    starts(&on("Claude", Some("")), "of-nobody");
    let again = on("Claude", Some("example.com"));
    for method in ["session/load", "session/resume", "session/fork"] {
        assert!(passes(&again, method, "of-the-site"), "{method}");
        for (sites, session) in [
            (&again, "of-the-person"),
            (&again, "never-seen"),
            (&again, ""),
            (&on("Claude", Some("other.example")), "of-the-site"),
            (&on("Codex", Some("example.com")), "of-the-site"),
            (&on("Claude", Some("")), "of-nobody"),
        ] {
            assert!(!passes(sites, method, session), "{method} {session}");
        }
    }
    // The person opens what they like, and what they opened is no website's any more.
    let person = on("Claude again", None);
    assert!(passes(&person, "session/load", "of-the-person"));
    assert!(passes(&person, "session/load", "of-the-site"));
    assert!(!passes(&again, "session/resume", "of-the-site"));
}

#[test]
fn a_session_whose_answer_is_an_error_is_nobodys() {
    let db = HostDb::open(None).expect("a database");
    let scope = Scope::new(Vec::new()).opening(Openings::new(
        db,
        "Claude".to_owned(),
        Some("example.com".to_owned()),
    ));
    let sites = scope.sites();
    let asked = json!({"jsonrpc": "2.0", "id": 3, "method": "session/new", "params": {"cwd": "/w", "mcpServers": []}});
    sites.check(&scope, &serde_json::to_vec(&asked).expect("JSON"));
    for answer in [
        json!({"jsonrpc": "2.0", "id": 3, "error": {"code": -32000, "message": "no"}}),
        // A later answer under the same id is not to the request for a session.
        json!({"jsonrpc": "2.0", "id": 3, "result": {"sessionId": "s1"}}),
    ] {
        sites.annotate(&serde_json::to_vec(&answer).expect("JSON"));
    }
    assert!(matches!(
        sites.check(&scope, &asks(4, "session/load", "s1")),
        Verdict::Refuse(Some(_))
    ));
}
