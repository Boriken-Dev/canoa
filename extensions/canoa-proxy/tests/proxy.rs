//! The extension as a host reads it: what it declares, what its plan says to run and publish, and the program it ships running as
//! that plan has it run.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "a test names what it uses from std"
)]

use std::io::{BufRead as _, BufReader, Read as _, Write as _};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::Arc;

use canoa::config_store::{json_of, value_of};
use canoa::contribution::{ContributeRequest, EnvAction, ExtensionContribution};
use canoa::host_daemon::{DaemonRequest, HostDaemon, Probe, port_in};
use canoa::setup::NeedKind;
use canoa_proxy::{
    CREDENTIAL, CREDENTIAL_VARIABLE, ProxyDaemon, ProxyExtension, READY_LINE, ROUTE,
    UPSTREAM_PASSWORD_VARIABLE,
};
use coqui_acp_api::guatiao::library::Registry;
use serde_json::json;

fn reach() -> impl canoa::reach::HostReach {
    canoa::reach::NoReach
}

fn contributed(settings: serde_json::Value) -> canoa::contribution::Contribution {
    ProxyExtension
        .contribute(
            ContributeRequest::new("linux", "x86_64", value_of(&settings)),
            &reach(),
        )
        .expect("contributes")
}

fn planned(settings: serde_json::Value) -> canoa::host_daemon::DaemonPlan {
    ProxyDaemon
        .plan(
            DaemonRequest::new("proxy", "linux", "x86_64", value_of(&settings)),
            &reach(),
        )
        .expect("plans")
}

#[test]
fn the_library_offers_the_extension_and_the_daemon_under_one_id() {
    let mut registry = Registry::new(canoa::brand::PROGRAM, "0");
    assert!(
        registry
            .register_local(canoa_proxy::LIBRARY, canoa_proxy::library)
            .expect("registers")
            .loaded()
            .is_some()
    );
    let registry = Arc::new(registry);
    assert!(
        registry
            .offers::<dyn ExtensionContribution>()
            .any(|offer| offer.id() == "proxy")
    );
    assert!(
        registry
            .offers::<dyn HostDaemon>()
            .any(|offer| offer.id() == "proxy_daemon")
    );
}

#[test]
fn it_declares_one_daemon_and_an_upstream_password_the_person_names_is_a_need() {
    let plain = contributed(json!({"enabled": true}));
    assert_eq!(plain.daemons.len(), 1);
    assert_eq!(plain.daemons[0].name, "proxy");
    assert!(plain.daemons[0].needs.is_empty() && !plain.daemons[0].required);
    assert_eq!(plain.daemons[0].problem(), None);

    let held = contributed(
        json!({"enabled": true, "upstream_password_secret": "corp_pw", "required": true}),
    );
    let need = &held.daemons[0].needs[0];
    assert_eq!(
        (need.kind, need.target.as_str()),
        (NeedKind::Secret, "corp_pw")
    );
    assert!(held.daemons[0].required);
    assert!(
        need.required,
        "the proxy cannot run without the password it is told to log in with"
    );
    assert_eq!(held.daemons[0].problem(), None);
}

#[test]
fn until_the_person_turns_it_on_it_declares_nothing() {
    for settings in [
        json!({}),
        json!({"enabled": false, "upstream_password_secret": "corp_pw", "required": true}),
    ] {
        let off = contributed(settings);
        assert!(
            off.daemons.is_empty() && off.needs.is_empty() && off.services.is_empty(),
            "{off:?}"
        );
        assert!(off.env.is_empty());
    }
}

#[test]
fn a_setting_it_does_not_know_is_refused_by_name() {
    let error = ProxyExtension
        .contribute(
            ContributeRequest::new("linux", "x86_64", value_of(&json!({"prot": 1}))),
            &reach(),
        )
        .expect_err("a typo");
    assert!(error.to_string().contains("prot"), "{error}");
}

#[test]
fn the_plan_runs_the_persons_program_with_secrets_as_references_and_announces_by_a_line() {
    let plan = planned(json!({
        "program": "tinyproxy",
        "args": ["-d"],
        "port": 3128,
        "upstream": "corp:8080",
        "upstream_user": "svc",
        "upstream_password_secret": "corp_pw",
    }));
    assert_eq!(plan.problem(), None);
    assert_eq!(plan.program, "tinyproxy");
    assert_eq!(
        plan.args,
        [
            "-d",
            "--listen",
            "127.0.0.1:3128",
            "--upstream",
            "corp:8080",
            "--upstream-user",
            "svc"
        ]
    );
    assert_eq!(plan.generate, [CREDENTIAL]);
    let secrets: Vec<(&str, &str)> = plan
        .env
        .iter()
        .map(|op| (op.name.as_str(), op.secret.as_deref().expect("a secret")))
        .collect();
    assert_eq!(
        secrets,
        [
            (CREDENTIAL_VARIABLE, CREDENTIAL),
            (UPSTREAM_PASSWORD_VARIABLE, "corp_pw")
        ]
    );
    assert!(
        plan.env.iter().all(|op| op.value.is_none()),
        "no value written out"
    );
    assert_eq!(plan.ready.probe, Probe::Line);
    assert_eq!(plan.ready.line.as_deref(), Some(READY_LINE));
    assert_eq!(planned(json!({})).program, canoa_proxy::DEFAULT_PROGRAM);
    assert_eq!(planned(json!({})).args, ["--listen", "127.0.0.1:0"]);
}

#[test]
fn what_it_publishes_names_the_port_and_the_credential_by_reference_only() {
    let plan = planned(json!({}));
    let published = &plan.publishes;
    let https = published
        .env
        .iter()
        .find(|op| op.name == "HTTPS_PROXY")
        .expect("HTTPS_PROXY");
    assert_eq!(https.action, EnvAction::Set);
    assert_eq!(
        https.template.as_deref(),
        Some("http://canoa:{secret:proxy_credential}@127.0.0.1:{port}")
    );
    assert!(https.value.is_none() && https.problem().is_none());
    let no_proxy = published
        .env
        .iter()
        .find(|op| op.name == "NO_PROXY")
        .expect("NO_PROXY");
    assert_eq!(
        no_proxy.action,
        EnvAction::SetDefault,
        "the person's own list stands"
    );
    let defaults = json_of(&published.defaults).expect("JSON");
    assert_eq!(
        defaults["network"]["routes"][ROUTE],
        json!({
            "provider": "manual",
            "settings": {
                "https_proxy": "127.0.0.1:{port}",
                "user": "canoa",
                "password_secret": "proxy_credential",
            },
        })
    );
    let shared = json_of(&published.shared).expect("JSON");
    assert_eq!(
        shared,
        json!({
            "endpoint": "127.0.0.1:{port}",
            "user": "canoa",
            "credential": {"secret": "proxy_credential"},
        })
    );
    let everything = format!("{published:?}");
    assert!(
        !everything.to_lowercase().contains("password\":"),
        "{everything}"
    );
}

fn example() -> PathBuf {
    let tests = std::env::current_exe().expect("a path");
    let profile = tests
        .ancestors()
        .skip(1)
        .find(|dir| dir.join("examples").is_dir())
        .expect("a test binary is under target/<profile>");
    let path = profile
        .join("examples")
        .join(format!("standin{}", std::env::consts::EXE_SUFFIX));
    assert!(
        path.exists(),
        "{} is built by `cargo build -p canoa-proxy --example standin`",
        path.display()
    );
    path
}

fn echo() -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").expect("binds");
    let port = listener.local_addr().expect("address").port();
    std::thread::spawn(move || {
        for connection in listener.incoming() {
            let Ok(mut stream) = connection else { return };
            std::thread::spawn(move || {
                let mut buffer = [0_u8; 64];
                while let Ok(read) = stream.read(&mut buffer) {
                    if read == 0 || stream.write_all(&buffer[..read]).is_err() {
                        return;
                    }
                }
            });
        }
    });
    port
}

#[test]
fn the_program_it_ships_listens_as_the_plan_says_serves_the_credential_and_ends_with_its_input() {
    let plan = planned(json!({}));
    let mut child = Command::new(example())
        .args(&plan.args)
        .env(CREDENTIAL_VARIABLE, "s3cret-from-the-store")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("starts");
    let mut out = BufReader::new(child.stdout.take().expect("piped"));
    let mut line = String::new();
    out.read_line(&mut line).expect("a line");
    let proxy = port_in(plan.ready.line.as_deref().expect("a line"), &line).expect("a port");

    let target = format!("127.0.0.1:{}", echo());
    let mut stream = TcpStream::connect(("127.0.0.1", proxy)).expect("connects");
    let login = data_encoding::BASE64.encode(b"canoa:s3cret-from-the-store");
    write!(
        stream,
        "CONNECT {target} HTTP/1.1\r\nHost: {target}\r\nProxy-Authorization: Basic {login}\r\n\r\n"
    )
    .expect("writes");
    let mut reader = BufReader::new(stream.try_clone().expect("clones"));
    let mut status = String::new();
    reader.read_line(&mut status).expect("a status");
    assert!(status.contains("200"), "{status}");
    reader
        .read_line(&mut String::new())
        .expect("the blank line");
    stream.write_all(b"ping").expect("tunnel write");
    let mut echoed = [0_u8; 4];
    reader.read_exact(&mut echoed).expect("tunnel read");
    assert_eq!(&echoed, b"ping");

    // The host closes its input when it stops, or dies.
    drop(child.stdin.take());
    let ended = child.wait().expect("ends");
    assert!(ended.success(), "{ended:?}");
}

fn identities_settings() -> serde_json::Value {
    json!({
        "enabled": true,
        "trust_dir": "/var/canoa/proxy",
        "identities": [
            {"hosts": ["api.corp.example", "*.mtls.example"], "identity_secret": "corp_identity", "password_secret": "corp_identity_pw"},
            {"hosts": ["10.1.2.3"], "identity_secret": "lab_identity"},
        ],
    })
}

#[test]
fn each_identity_is_a_required_need_so_the_first_start_screen_and_canoa_setup_ask_for_it() {
    let held = contributed(identities_settings());
    let needs: Vec<(&str, &str, bool)> = held.daemons[0]
        .needs
        .iter()
        .map(|need| (need.id.as_str(), need.target.as_str(), need.required))
        .collect();
    assert_eq!(
        needs,
        [
            ("identity_1", "corp_identity", true),
            ("identity_1_password", "corp_identity_pw", true),
            ("identity_2", "lab_identity", true),
        ]
    );
    assert!(
        held.daemons[0]
            .needs
            .iter()
            .all(|need| need.kind == NeedKind::Secret)
    );
    assert_eq!(held.daemons[0].problem(), None);
    // Only the file asks for a file: the screens offer to pick one for it, and for no password.
    let takes_file: Vec<&str> = held.daemons[0]
        .needs
        .iter()
        .filter(|need| need.schema.is_some())
        .map(|need| need.id.as_str())
        .collect();
    assert_eq!(takes_file, ["identity_1", "identity_2"]);
    let off = contributed(json!({"identities": [{"hosts": ["a"], "identity_secret": "x"}]}));
    assert!(
        off.daemons.is_empty(),
        "nothing is asked for until the proxy is on"
    );
}

#[test]
fn an_identity_with_no_hosts_or_a_secret_that_is_no_id_is_refused_by_name() {
    for (settings, word) in [
        (
            json!({"enabled": true, "identities": [{"hosts": [], "identity_secret": "x"}]}),
            "identities[0]",
        ),
        (
            json!({"enabled": true, "identities": [{"hosts": ["a b"], "identity_secret": "x"}]}),
            "identities[0]",
        ),
        (
            json!({"enabled": true, "identities": [{"hosts": ["a"], "identity_secret": "No Id"}]}),
            "No Id",
        ),
        (
            json!({"enabled": true, "identities": [{"hosts": ["a"], "identity_secret": "x", "password": "p"}]}),
            "password",
        ),
    ] {
        let error = ProxyExtension
            .contribute(
                ContributeRequest::new("linux", "x86_64", value_of(&settings)),
                &reach(),
            )
            .expect_err("refused");
        assert!(error.to_string().contains(word), "{error}");
    }
}

#[test]
fn the_plan_gives_the_program_each_identity_and_the_authority_as_secret_references() {
    let plan = planned(identities_settings());
    assert_eq!(plan.problem(), None);
    assert_eq!(
        plan.args,
        [
            "--listen",
            "127.0.0.1:0",
            "--trust-dir",
            "/var/canoa/proxy",
            "--present",
            "api.corp.example,*.mtls.example",
            "--present",
            "10.1.2.3",
        ]
    );
    let secrets: Vec<(&str, &str)> = plan
        .env
        .iter()
        .map(|op| (op.name.as_str(), op.secret.as_deref().expect("a secret")))
        .collect();
    assert_eq!(
        secrets,
        [
            ("CANOA_PROXY_CREDENTIAL", "proxy_credential"),
            ("CANOA_PROXY_IDENTITY_PASSWORD_0", "corp_identity_pw"),
            ("CANOA_PROXY_AUTHORITY", "proxy_authority"),
        ]
    );
    // An identity may be far larger than a variable can be, so the host hands it over as a file.
    let files: Vec<(&str, &str)> = plan
        .secret_files
        .iter()
        .map(|file| (file.variable.as_str(), file.secret.as_str()))
        .collect();
    assert_eq!(
        files,
        [
            ("CANOA_PROXY_IDENTITY_0", "corp_identity"),
            ("CANOA_PROXY_IDENTITY_1", "lab_identity"),
        ]
    );
    assert!(
        plan.env.iter().all(|op| op.value.is_none()),
        "no value written out"
    );
    assert_eq!(plan.generate, ["proxy_credential", "proxy_authority"]);
}

#[test]
fn while_an_identity_is_set_programs_are_told_to_trust_the_authority_beside_the_system_roots() {
    let plan = planned(identities_settings());
    let published = &plan.publishes;
    let value = |name: &str| {
        published
            .env
            .iter()
            .find(|op| op.name == name)
            .and_then(|op| op.value.clone())
    };
    let roots = std::path::Path::new("/var/canoa/proxy").join("proxy-roots.pem");
    let only = std::path::Path::new("/var/canoa/proxy").join("proxy-ca.pem");
    for name in ["SSL_CERT_FILE", "REQUESTS_CA_BUNDLE", "CURL_CA_BUNDLE"] {
        assert_eq!(value(name).as_deref(), roots.to_str(), "{name}");
    }
    assert_eq!(value("NODE_EXTRA_CA_CERTS").as_deref(), only.to_str());
    assert!(published.env.iter().all(|op| op.problem().is_none()));

    let without = planned(json!({"enabled": true}));
    assert!(
        without
            .publishes
            .env
            .iter()
            .all(|op| !["SSL_CERT_FILE", "NODE_EXTRA_CA_CERTS"].contains(&op.name.as_str())),
        "a proxy with no identity changes no program's roots"
    );
    assert!(without.args.iter().all(|arg| arg != "--present"));
    assert_eq!(without.generate, ["proxy_credential"]);
}

#[test]
fn identities_need_a_folder_for_what_programs_trust() {
    let error = ProxyDaemon
        .plan(
            DaemonRequest::new(
                "proxy",
                "linux",
                "x86_64",
                value_of(&json!({"enabled": true, "identities": [{"hosts": ["a"], "identity_secret": "x"}]})),
            ),
            &reach(),
        )
        .expect_err("no folder is known");
    assert!(error.to_string().contains("trust_dir"), "{error}");
}
