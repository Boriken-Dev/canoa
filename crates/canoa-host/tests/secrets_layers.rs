//! `[secrets]` of a running host is what every canoa.cfg layer says together: a lower file's provider answers, a change of any
//! layer is followed, the person's own value wins, and each entry's row says which layer gives it.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "tests name what they use from std"
)]

mod linked;
mod support;

use std::path::PathBuf;

use serde_json::{Value, json};
use sha2::Digest as _;
use support::{Scratch, example, host_binary, quoted};

/// Made-up values, told apart by which provider entry gave them.
const LOWER: &str = "zq9-not-a-real-secret-lower";
const OTHER: &str = "zq9-not-a-real-secret-other";

/// A running host over a lower canoa.cfg and the person's own.
struct Layered {
    lower: PathBuf,
    own: PathBuf,
    link: canoa_host::Link,
    serving: Option<canoa_host::Serving>,
    scratch: Scratch,
    sent: std::cell::Cell<u64>,
}

impl Drop for Layered {
    fn drop(&mut self) {
        if let Some(serving) = self.serving.take() {
            serving.stopper().stop();
        }
    }
}

impl Layered {
    /// A host whose lower file holds `lower`, made from the scratch folder, and whose own file holds what a host needs to serve.
    fn start(lower: impl FnOnce(&Scratch) -> String) -> Self {
        let scratch = Scratch::new();
        std::fs::write(scratch.0.join("lower-value"), LOWER).expect("a secret");
        std::fs::write(scratch.0.join("other-value"), OTHER).expect("a secret");
        let library = example("startup_standin", true);
        let digest = data_encoding::HEXLOWER.encode(&sha2::Sha256::digest(
            std::fs::read(&library).expect("the fixture library"),
        ));
        let lower_file = scratch.0.join("lower.cfg");
        std::fs::write(&lower_file, lower(&scratch)).expect("the lower canoa.cfg");
        let own = scratch.0.join("canoa.cfg");
        std::fs::write(
            &own,
            format!(
                "[host.control]\nlisten = \"127.0.0.1:0\"\n\n[host.extensions.startup]\nlibrary = {}\nprovider = \"startup_fixture\"\nsha256 = \"{digest}\"\n",
                quoted(&library.display().to_string()),
            ),
        )
        .expect("the own canoa.cfg");
        let layers = canoa_host::config::Layers::from_files(vec![lower_file.clone(), own.clone()]);
        let config = canoa_host::Config::load_layers(&layers).expect("the configuration parses");
        let options = canoa_host::ServeOptions::new(host_binary())
            .with_nothing_to_serve(true)
            .with_config_file(&own)
            .with_account_layers(layers)
            .with_state_dir(scratch.0.join("home"));
        let identity =
            cabuya::auth::Identity::generate(cabuya::auth::Method::Noise).expect("a key");
        let trust = canoa_host::Home::at(&scratch.0).store();
        let serving =
            canoa_host::Serving::bind(&config, identity, trust, &options).expect("the host binds");
        let link = serving.local().open("@control").expect("a control link");
        Self {
            lower: lower_file,
            own,
            link,
            serving: Some(serving),
            scratch,
            sent: std::cell::Cell::new(0),
        }
    }

    fn call(&self, method: &str, params: Value) -> Value {
        let id = self.sent.get() + 1;
        self.sent.set(id);
        linked::send(
            &self.link,
            &json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}),
        );
        loop {
            let message = linked::next(&self.link).expect("an answer");
            if message["id"].as_u64() == Some(id) {
                return message;
            }
        }
    }

    fn done(&self, method: &str, params: Value) {
        let answer = self.call(method, params);
        assert!(answer.get("error").is_none(), "{method}: {answer}");
    }

    /// What the entry `provider` answers for the name `token`.
    fn value_of(&self, provider: &str) -> Value {
        self.call(
            "secrets/reveal",
            json!({"provider": provider, "name": "token"}),
        )["result"]["value"]
            .clone()
    }

    /// The row of the entry `name` in `secrets/providers`, or null.
    fn row(&self, name: &str) -> Value {
        let listed = self.call("secrets/providers", json!({}));
        let entries = listed["result"]["entries"].as_array().expect("entries");
        entries
            .iter()
            .find(|entry| entry["name"] == name && entry["origin"] == "configured")
            .cloned()
            .unwrap_or(Value::Null)
    }

    fn looks_nearby(&self) -> Value {
        let listed = self.call("secrets/providers", json!({}));
        let all = listed["result"]["providers"].as_array().expect("providers");
        all.iter()
            .find(|each| each["id"] == "guacara-remote")
            .expect("offered")["nearby"]
            .clone()
    }

    fn own_text(&self) -> String {
        std::fs::read_to_string(&self.own).expect("the own canoa.cfg")
    }

    fn lower_text(&self) -> String {
        std::fs::read_to_string(&self.lower).expect("the lower canoa.cfg")
    }

    fn file(&self, name: &str) -> String {
        self.scratch.0.join(name).display().to_string()
    }
}

/// The entry `name` of the stand-in vault, which gives the text of the file `value` of `scratch`.
fn entry(scratch: &Scratch, name: &str, value: &str) -> String {
    format!(
        "[secrets.providers.{name}]\nprovider = \"startup_vault\"\nsecret_file = {}\n",
        quoted(&scratch.0.join(value).display().to_string()),
    )
}

#[test]
fn a_provider_only_a_lower_file_defines_answers_and_its_row_names_that_file() {
    let host = Layered::start(|scratch| entry(scratch, "shared", "lower-value"));
    assert_eq!(host.value_of("shared"), LOWER);
    let row = host.row("shared");
    let layer = row["layer"].as_str().unwrap_or_default();
    assert!(layer.contains("lower.cfg"), "{row}");
    assert_eq!(row["overrides"], Value::Null, "{row}");
    assert_eq!(row["off"], false, "{row}");
}

#[test]
fn a_change_of_a_lower_file_is_followed_while_the_host_runs() {
    let host = Layered::start(|scratch| entry(scratch, "shared", "lower-value"));
    assert_eq!(host.row("added"), Value::Null);
    let added = format!(
        "{}\n{}",
        host.lower_text(),
        entry(&host.scratch, "added", "other-value")
    );
    std::fs::write(&host.lower, added).expect("the lower canoa.cfg");
    assert_eq!(host.value_of("added"), OTHER);
    std::fs::write(&host.lower, "").expect("the lower canoa.cfg");
    assert_eq!(host.row("shared"), Value::Null);
    assert_eq!(host.row("added"), Value::Null);
}

#[test]
fn the_persons_false_wins_over_a_lower_true_and_is_written_to_their_own_file() {
    let host = Layered::start(|_| "[secrets]\nlook_nearby = true\n".to_owned());
    let lower = host.lower_text();
    assert_eq!(host.looks_nearby(), "always");
    host.done("secrets/look_nearby", json!({"always": false}));
    assert!(
        host.own_text().contains("look_nearby = false"),
        "{}",
        host.own_text()
    );
    assert_eq!(host.looks_nearby(), "asked");
    assert_eq!(host.lower_text(), lower);
}

#[test]
fn a_lower_files_entry_is_switched_off_and_on_again_in_the_persons_own_file_alone() {
    let host = Layered::start(|scratch| {
        format!(
            "[secrets.names]\ntoken = \"shared\"\n\n{}",
            entry(scratch, "shared", "lower-value")
        )
    });
    let lower = host.lower_text();
    host.done(
        "secrets/configure",
        json!({"name": "shared", "enabled": false}),
    );
    assert!(
        host.own_text().contains("enabled = false"),
        "{}",
        host.own_text()
    );
    assert_eq!(host.value_of("shared"), Value::Null);
    let row = host.row("shared");
    assert_eq!(row["off"], true, "{row}");
    assert_eq!(row["provider"], "startup_vault", "{row}");
    assert!(
        row["layer"]
            .as_str()
            .unwrap_or_default()
            .contains("lower.cfg"),
        "{row}"
    );
    // The line of `names` that points at it does not take the rest of the section with it.
    assert_eq!(host.row("form")["provider"], "form");
    host.done(
        "secrets/configure",
        json!({"name": "shared", "enabled": true}),
    );
    assert!(!host.own_text().contains("[secrets"), "{}", host.own_text());
    assert_eq!(host.value_of("shared"), LOWER);
    assert_eq!(host.row("shared")["off"], false);
    assert_eq!(host.lower_text(), lower);
}

#[test]
fn the_persons_own_entry_replaces_a_lower_one_whole_and_removing_it_brings_the_lower_one_back() {
    let host = Layered::start(|scratch| {
        format!(
            "{}keep = \"close\"\n",
            entry(scratch, "shared", "lower-value")
        )
    });
    let lower = host.lower_text();
    assert_eq!(host.row("shared")["keep"], "close");
    host.done(
        "secrets/configure",
        json!({"name": "shared", "provider": "startup_vault",
            "settings": {"secret_file": host.file("other-value")}}),
    );
    assert_eq!(host.value_of("shared"), OTHER);
    let row = host.row("shared");
    assert_eq!(row["layer"], Value::Null, "{row}");
    assert!(
        row["overrides"]
            .as_str()
            .unwrap_or_default()
            .contains("lower.cfg"),
        "{row}"
    );
    // Nothing of the lower table is left in the person's: its `keep` among them.
    assert_eq!(row["keep"], "session", "{row}");
    host.done(
        "secrets/configure",
        json!({"name": "shared", "remove": true}),
    );
    assert_eq!(host.value_of("shared"), LOWER);
    assert_eq!(host.row("shared")["overrides"], Value::Null);
    assert_eq!(host.lower_text(), lower);
}
