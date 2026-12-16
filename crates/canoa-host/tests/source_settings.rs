//! The settings a source file declares, read without running it and compared with the policy in force: the form the application
//! draws before a source is added, canoa.cfg's check of the entry, and the host's start.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "tests name what they use from std"
)]

mod linked;
mod support;

use std::process::Stdio;
use std::time::{Duration, Instant};

use linked::{Hosted, entry, next, send};
use serde_json::{Value, json};
use support::{Scratch, example, host_command, quoted};

/// The policy of these tests: a prefix is one of two, and a prefix file is refused.
const RULES: &str = "[policies.default.\"source.prefix\"]\nexpect = \"one_of\"\nvalues = [\"kept\", \"other\"]\n\n\
                     [policies.default.\"source.prefix_file\"]\nexpect = \"absent\"\non_unmet = \"refuse\"\n\n";

fn source() -> String {
    example("echo_source", true).to_string_lossy().into_owned()
}

fn source_entry(settings: &str) -> String {
    format!(
        "[host.providers.source]\nsource = {}\nprovider = \"source_echo\"\n[host.providers.source.source_settings]\n{settings}\n",
        quoted(&source())
    )
}

fn call(link: &canoa_host::Link, id: u64, method: &str, params: &Value) -> Result<Value, Value> {
    send(
        link,
        &json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}),
    );
    loop {
        let message = next(link).expect("an answer");
        if message["id"] == id && message.get("method").is_none() {
            return match message.get("error") {
                Some(error) => Err(error.clone()),
                None => Ok(message["result"].clone()),
            };
        }
    }
}

fn said<'a>(answer: &'a Value, path: &str) -> Option<&'a Value> {
    answer["said"]
        .as_array()?
        .iter()
        .find(|row| row["path"] == path)
}

#[test]
fn a_source_files_form_is_read_before_it_is_added_and_the_policy_speaks_of_what_is_entered() {
    let host = Hosted::start(&format!("{RULES}{}", entry("probe", "")));
    let link = host.local.open("@control").expect("a link");

    // The schema the file declares comes back with nothing of the file started.
    let form = call(
        &link,
        1,
        "providers/source_settings",
        &json!({"file": source(), "settings": {"prefix": "kept"}}),
    )
    .expect("the form");
    let members = form["schema"]["properties"]
        .as_object()
        .expect("the file's own settings");
    assert!(members.contains_key("prefix"), "{form}");
    assert!(members.contains_key("prefix_file"), "{form}");
    assert_eq!(
        form["said"],
        json!([]),
        "a value a rule accepts says nothing"
    );

    // A rule that reports says so beside the setting, and one that refuses says it refuses.
    let other = call(
        &link,
        2,
        "providers/source_settings",
        &json!({"file": source(), "settings": {"prefix": "nope"}}),
    )
    .expect("the form");
    let row = said(&other, "prefix").expect("the rule speaks of prefix");
    assert_eq!(row["refused"], false, "{other}");
    let text = row["text"].as_str().expect("words");
    assert!(
        text.contains("source.prefix") && text.contains("policy default"),
        "{text}"
    );
    let refused = call(
        &link,
        3,
        "providers/source_settings",
        &json!({"file": source(), "settings": {"prefix": "kept", "prefix_file": "x.txt"}}),
    )
    .expect("the form");
    assert_eq!(
        said(&refused, "prefix_file").expect("the rule speaks")["refused"],
        true,
        "{refused}"
    );
    assert!(said(&refused, "prefix").is_none(), "{refused}");

    // Anything that is no source file, and a call that names none, are refused.
    let not_source = call(
        &link,
        4,
        "providers/source_settings",
        &json!({"file": example("stdio_agent", false).to_string_lossy()}),
    )
    .expect_err("an executable is no source file");
    assert_eq!(not_source["code"], -32002, "{not_source}");
    let bare = call(&link, 5, "providers/source_settings", &json!({})).expect_err("no file");
    assert_eq!(bare["code"], -32602, "{bare}");

    // The same rules refuse the add of an entry whose settings one refuses, and let one they accept through.
    let add = |settings: Value| {
        json!({"section": "host", "value": {"providers": {"added": {
            "source": source(), "provider": "source_echo", "source_settings": settings
        }}}})
    };
    let accepted = call(&link, 6, "config/check", &add(json!({"prefix": "kept"})));
    assert!(accepted.is_ok(), "{accepted:?}");
    let refusal = call(
        &link,
        7,
        "config/check",
        &add(json!({"prefix": "kept", "prefix_file": "x.txt"})),
    )
    .expect_err("the policy refuses it");
    let why = refusal["message"].as_str().expect("the rule's words");
    assert!(
        why.contains("policy default refuses it") && why.contains("source.prefix_file"),
        "{why}"
    );
    host.stop();
}

/// What `serve` does on `config`: whether it came to listen, or ended, and its error output.
fn serve_ends(config: &str) -> Option<String> {
    let scratch = Scratch::new();
    let file = scratch.0.join("canoa.cfg");
    std::fs::write(&file, config).expect("canoa.cfg");
    let mut child = host_command()
        .arg("serve")
        .arg("--config")
        .arg(&file)
        .args(["--method", support::method().name()])
        .env("AGENTIC_PEER_HOME", scratch.0.join("home"))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .expect("the host starts");
    let until = Instant::now() + Duration::from_secs(60);
    loop {
        if child.try_wait().expect("waited").is_some() {
            let out = child.wait_with_output().expect("its output");
            return Some(String::from_utf8_lossy(&out.stderr).into_owned());
        }
        if Instant::now() > until {
            let _ = child.kill();
            let _ = child.wait();
            return None;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

#[test]
fn a_host_does_not_start_an_entry_whose_source_settings_a_rule_refuses() {
    let refused = serve_ends(&format!(
        "{RULES}{}",
        source_entry("prefix = \"kept\"\nprefix_file = \"x.txt\"")
    ))
    .expect("the host ends instead of serving the entry");
    assert!(
        refused.contains("policy default refuses it") && refused.contains("source.prefix_file"),
        "{refused}"
    );
}

#[test]
fn an_entry_a_rule_only_reports_is_listed_by_check_with_the_setting_named() {
    let scratch = Scratch::new();
    let file = scratch.0.join("canoa.cfg");
    std::fs::write(
        &file,
        format!("{RULES}{}", source_entry("prefix = \"nope\"")),
    )
    .expect("canoa.cfg");
    let out = host_command()
        .args(["check", "--format", "json", "--config"])
        .arg(&file)
        .env("AGENTIC_PEER_HOME", scratch.0.join("home"))
        .output()
        .expect("the command runs");
    assert!(out.status.success(), "{out:?}");
    let said = String::from_utf8_lossy(&out.stdout);
    assert!(
        said.contains("\"warning\"")
            && said.contains("source setting prefix")
            && said.contains("source.prefix"),
        "{said}"
    );
    // A value the rule accepts is listed as nothing.
    std::fs::write(
        &file,
        format!("{RULES}{}", source_entry("prefix = \"kept\"")),
    )
    .expect("canoa.cfg");
    let quiet = host_command()
        .args(["check", "--format", "json", "--config"])
        .arg(&file)
        .env("AGENTIC_PEER_HOME", scratch.0.join("home"))
        .output()
        .expect("the command runs");
    assert!(
        !String::from_utf8_lossy(&quiet.stdout).contains("\"warning\""),
        "{quiet:?}"
    );
}
