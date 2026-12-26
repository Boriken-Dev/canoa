//! The proxy's identities as the rows of its Settings section: what the section says it is, the rows each control method keeps in
//! `[ext.proxy]`, the file and the password that arrive apart from them, and what is shown of an identity (never its key, its file
//! or its password).
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "a test names what it uses from std"
)]

mod common;

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, PoisonError};

use canoa::config_store::value_of;
use canoa::contribution::{ContributeRequest, ExtensionContribution};
use canoa::reach::NoReach;
use canoa::session_service::{
    Context, ControlCall, ControlReply, Refusal, ServiceHost, SessionService,
};
use canoa::settings_section::SettingsSection;
use canoa_proxy::ProxyExtension;
use canoa_proxy::identities::{ProxySection, ProxyService};
use common::{client, pem, pkcs12};
use p12_keystore::EncryptionAlgorithm;
use serde_json::{Value, json};

const AES: EncryptionAlgorithm = EncryptionAlgorithm::PbeWithHmacSha256AndAes256;

/// A password no answer, listing or refusal may repeat.
const CANARY: &str = "canary-password-8c41";

/// A host whose `[ext.proxy]` and secrets are in memory.
struct Memory {
    table: Mutex<String>,
    secrets: Mutex<BTreeMap<String, String>>,
}

impl Memory {
    fn with(table: &str) -> Arc<Self> {
        Arc::new(Self {
            table: Mutex::new(table.to_owned()),
            secrets: Mutex::new(BTreeMap::new()),
        })
    }

    fn table(&self) -> Value {
        serde_json::from_str(&self.table.lock().unwrap_or_else(PoisonError::into_inner))
            .expect("JSON")
    }

    fn secret(&self, id: &str) -> Option<String> {
        self.secrets
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(id)
            .cloned()
    }

    fn secret_ids(&self) -> Vec<String> {
        self.secrets
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .keys()
            .cloned()
            .collect()
    }
}

impl ServiceHost for Memory {
    fn config(&self, _: &str) -> Result<String, String> {
        Ok("{}".to_owned())
    }
    fn set_config(&self, _: &str, _: &[&str], _: Option<&str>) -> Result<(), String> {
        Err("not under [host.services]".to_owned())
    }
    fn ext_config(&self, extension: &str) -> Result<String, String> {
        assert_eq!(extension, "proxy");
        Ok(self
            .table
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone())
    }
    fn set_ext_config(&self, extension: &str, table: Option<&str>) -> Result<(), String> {
        assert_eq!(extension, "proxy");
        let text = table.unwrap_or("{}");
        serde_json::from_str::<serde_json::Map<String, Value>>(text)
            .map_err(|why| why.to_string())?;
        *self.table.lock().unwrap_or_else(PoisonError::into_inner) = text.to_owned();
        Ok(())
    }
    fn ext_secret(&self, id: &str) -> Result<Option<String>, String> {
        Ok(self.secret(id))
    }
    fn put_ext_secret(&self, id: &str, value: &str) -> Result<(), String> {
        self.secrets
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(id.to_owned(), value.to_owned());
        Ok(())
    }
    fn forget_ext_secret(&self, id: &str) -> Result<(), String> {
        self.secrets
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(id);
        Ok(())
    }
    fn secret(&self, _: &str, _: &str) -> Result<Option<String>, String> {
        Ok(None)
    }
    fn put_secret(&self, _: &str, _: &str, _: &str) -> Result<(), String> {
        Ok(())
    }
    fn forget_secrets(&self, _: &str) -> Result<(), String> {
        Ok(())
    }
    fn secrets_note(&self) -> Option<String> {
        None
    }
    fn registries(&self) -> Vec<Arc<coqui_acp_api::guatiao::library::Registry>> {
        Vec::new()
    }
    fn new_id(&self) -> Result<String, String> {
        Ok("id".to_owned())
    }
}

/// A host and the context that names it, held for as long as the test runs.
struct Setup {
    host: Arc<Memory>,
    context: Context,
    _registration: canoa::session_service::Registration,
}

fn setup(table: &str) -> Setup {
    let host = Memory::with(table);
    let registration = canoa::session_service::register(host.clone());
    Setup {
        host,
        context: registration.context(),
        _registration: registration,
    }
}

impl Setup {
    fn call(&self, method: &str, params: &Value) -> Result<Value, ControlReply> {
        let reply = ProxyService
            .control(
                self.context.clone(),
                ControlCall::new(method, params.to_string()),
                &NoReach,
            )
            .expect("answers");
        match reply.refusal {
            Some(_) => Err(reply),
            None => Ok(serde_json::from_str(&reply.result.expect("a result")).expect("JSON")),
        }
    }

    fn refusal(&self, method: &str, params: &Value) -> (Refusal, String) {
        let reply = self.call(method, params).expect_err("refused");
        (
            reply.refusal.expect("a refusal"),
            reply.message.unwrap_or_default(),
        )
    }

    fn list(&self) -> Value {
        self.call("list", &json!({})).expect("lists")
    }

    fn add(&self, name: &str, hosts: &[&str]) {
        self.call(
            "add",
            &json!({"name": name, "kind": "identity", "hosts": hosts}),
        )
        .expect("added");
    }

    fn input(&self, name: &str, input: &str, value: &str) -> Result<Value, ControlReply> {
        self.call(
            "input",
            &json!({"name": name, "kind": "identity", "input": input, "value": value,
                    "request": {"peer": "owner", "link": 3}}),
        )
    }
}

fn base64(bytes: &[u8]) -> String {
    data_encoding::BASE64.encode(bytes)
}

fn p12(common: &str, password: &str) -> Vec<u8> {
    let made = client(common, 0);
    pkcs12(&made.chain, &made.key, password, AES)
}

fn pem_file(common: &str) -> String {
    let made = client(common, 0);
    let mut text = String::new();
    for der in &made.chain {
        text.push_str(&pem("CERTIFICATE", der));
    }
    text.push_str(&pem("PRIVATE KEY", &made.key));
    text
}

#[test]
fn the_library_offers_the_service_and_the_section_whose_collection_names_its_methods() {
    let mut registry = coqui_acp_api::guatiao::library::Registry::new(canoa::brand::PROGRAM, "0");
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
            .offers::<dyn SessionService>()
            .any(|offer| offer.id() == "proxy_service")
    );
    assert!(
        registry
            .offers::<dyn SettingsSection>()
            .any(|offer| offer.id() == "proxy_section")
    );

    let info = ProxySection.describe().expect("described");
    assert_eq!(info.problem(), None);
    let collection = info.collection.expect("a collection");
    assert_eq!(
        (
            collection.list.as_str(),
            collection.add.as_str(),
            collection.remove.as_str()
        ),
        ("proxy/list", "proxy/add", "proxy/remove")
    );
    assert_eq!(collection.input.as_deref(), Some("proxy/input"));
    assert_eq!(collection.edit.as_deref(), Some("proxy/edit"));
    assert_eq!(collection.test.as_deref(), Some("proxy/test"));
    let service = ProxyService.describe().expect("described");
    assert_eq!((service.id.as_str(), service.problem()), ("proxy", None));
    assert!(service.tools.is_empty() && service.server.is_none());
}

#[test]
fn a_kind_of_row_asks_for_hosts_and_takes_a_file_and_a_password_beside_them() {
    let at = setup("{}");
    let listed = at.list();
    assert_eq!(listed["identities"], json!([]));
    let kind = &listed["kinds"][0];
    assert_eq!(kind["id"], "identity");
    assert_eq!(kind["schema"]["properties"]["hosts"]["type"], "array");
    assert!(kind["form"].is_object());
    assert_eq!(
        kind["inputs"],
        json!([
            {"id": "identity", "title": "Identity file", "control": "file", "required": true,
             "detail": kind["inputs"][0]["detail"]},
            {"id": "password", "title": "Password", "control": "secret", "required": false,
             "detail": kind["inputs"][1]["detail"]},
        ])
    );
}

#[test]
fn a_row_is_added_to_ext_proxy_with_the_secrets_it_will_be_given_and_nothing_else_of_the_table_changes()
 {
    let at = setup(r#"{"enabled": true, "upstream": "corp.example:8080"}"#);
    at.add("corp", &["api.corp.example", " *.mtls.example "]);
    let table = at.host.table();
    assert_eq!(table["enabled"], true);
    assert_eq!(table["upstream"], "corp.example:8080");
    assert_eq!(
        table["identities"],
        json!([{
            "name": "corp",
            "hosts": ["api.corp.example", "*.mtls.example"],
            "identity_secret": "proxy_identity_corp",
        }])
    );
    // The table is one the extension reads: its row is a need for the file, which asks for a file.
    let held = ProxyExtension
        .contribute(
            ContributeRequest::new("linux", "x86_64", value_of(&table)),
            &NoReach,
        )
        .expect("contributes");
    let need = &held.daemons[0].needs[0];
    assert_eq!(
        (need.id.as_str(), need.target.as_str()),
        ("identity_1", "proxy_identity_corp")
    );
    assert!(need.schema.is_some(), "the screens offer to pick the file");

    let listed = at.list();
    let row = &listed["identities"][0];
    assert_eq!(row["name"], "corp");
    assert_eq!(row["kind"], "identity");
    assert_eq!(row["state"], "waiting for its file");
    assert_eq!(
        row["settings"]["hosts"],
        json!(["api.corp.example", "*.mtls.example"])
    );
    assert!(
        row["details"]
            .as_array()
            .expect("details")
            .iter()
            .any(|line| line == "File kept as proxy_identity_corp")
    );
}

#[test]
fn a_row_with_a_bad_name_no_hosts_a_bad_host_a_name_taken_or_another_kind_is_refused() {
    let at = setup("{}");
    for bad in [
        json!({"name": "", "hosts": ["a"]}),
        json!({"name": "Has Space", "hosts": ["a"]}),
        json!({"name": "ok", "hosts": []}),
        json!({"name": "ok", "hosts": ["a b"]}),
        json!({"name": "ok", "hosts": ["a,b"]}),
        json!({"name": "ok", "kind": "other", "hosts": ["a"]}),
    ] {
        let (why, _) = at.refusal("add", &bad);
        assert_eq!(why, Refusal::BadParams, "{bad}");
    }
    assert_eq!(at.host.table(), json!({}), "nothing was written");
    at.add("corp", &["a.example"]);
    let (why, message) = at.refusal("add", &json!({"name": "corp", "hosts": ["b.example"]}));
    assert_eq!(why, Refusal::Refused);
    assert!(message.contains("already"), "{message}");
}

#[test]
fn a_pkcs12_file_that_needs_a_password_waits_for_it_and_is_shown_by_its_subject_and_end_date_once_it_opens()
 {
    let at = setup(r#"{"enabled": true}"#);
    at.add("corp", &["api.corp.example"]);
    let file = p12("alice", CANARY);
    at.input("corp", "identity", &base64(&file)).expect("kept");
    // A file that is not text is kept as base64, the text its reader takes.
    assert_eq!(at.host.secret("proxy_identity_corp"), Some(base64(&file)));
    assert_eq!(
        at.list()["identities"][0]["state"],
        "waiting for its password"
    );

    // A wrong password is refused, in words that hold neither password, and nothing is kept.
    let (why, message) = at
        .input("corp", "password", "not-it")
        .map(|_| ())
        .map_err(|reply| (reply.refusal, reply.message.unwrap_or_default()))
        .expect_err("refused");
    assert_eq!(why, Some(Refusal::Refused));
    assert!(message.contains("password"), "{message}");
    assert!(
        !message.contains("not-it") && !message.contains(CANARY),
        "{message}"
    );
    assert_eq!(at.host.secret("proxy_identity_corp_password"), None);
    assert!(
        at.host.table()["identities"][0]
            .get("password_secret")
            .is_none()
    );

    at.input("corp", "password", CANARY).expect("kept");
    assert_eq!(
        at.host.secret("proxy_identity_corp_password").as_deref(),
        Some(CANARY)
    );
    assert_eq!(
        at.host.table()["identities"][0]["password_secret"],
        "proxy_identity_corp_password"
    );
    let listed = at.list();
    let row = &listed["identities"][0];
    assert_eq!(row["state"], "ready");
    let details: Vec<&str> = row["details"]
        .as_array()
        .expect("details")
        .iter()
        .filter_map(Value::as_str)
        .collect();
    assert!(details.contains(&"Subject CN=alice"), "{details:?}");
    assert!(details.contains(&"Ends 4096-01-01"), "{details:?}");
    assert!(details.contains(&"Hosts api.corp.example"), "{details:?}");
    // What is listed never holds the password, the file or the key.
    let said = listed.to_string();
    assert!(!said.contains(CANARY), "{said}");
    assert!(!said.contains(&base64(&file)[..40]), "{said}");
    let table = at.host.table().to_string();
    assert!(
        !table.contains(CANARY) && !table.contains(&base64(&file)[..40]),
        "{table}"
    );
}

#[test]
fn a_pem_file_is_kept_as_its_text_and_a_pkcs12_file_with_no_password_is_ready_at_once() {
    let at = setup("{}");
    at.add("pem", &["a.example"]);
    let text = pem_file("bob");
    at.input("pem", "identity", &base64(text.as_bytes()))
        .expect("kept");
    assert_eq!(
        at.host.secret("proxy_identity_pem").as_deref(),
        Some(text.as_str())
    );
    let listed = at.list();
    assert_eq!(listed["identities"][0]["state"], "ready");
    assert!(
        listed["identities"][0]["details"]
            .to_string()
            .contains("CN=bob")
    );

    at.add("plain", &["b.example"]);
    at.input("plain", "identity", &base64(&p12("carol", "")))
        .expect("kept");
    assert_eq!(at.list()["identities"][1]["state"], "ready");
}

#[test]
fn a_file_that_is_no_identity_is_refused_by_its_cause_and_never_quoted() {
    let at = setup("{}");
    at.add("corp", &["a.example"]);
    for (value, word) in [
        (base64(b"plain words, not a certificate"), "cannot be read"),
        (
            base64(b"-----BEGIN CERTIFICATE-----\nAAAA\n-----END CERTIFICATE-----\n"),
            "no private key",
        ),
        (CANARY.to_owned(), "base64"),
        (String::new(), "empty"),
    ] {
        let refusal = at.input("corp", "identity", &value).expect_err("refused");
        let message = refusal.message.unwrap_or_default();
        assert!(message.contains(word), "{word}: {message}");
        assert!(!message.contains(CANARY), "{message}");
    }
    assert_eq!(at.host.secret_ids(), Vec::<String>::new());
    let (why, _) = at.refusal(
        "input",
        &json!({"name": "corp", "kind": "identity", "input": "nothing", "value": "x"}),
    );
    assert_eq!(why, Refusal::BadParams);
}

#[test]
fn a_certificate_past_its_end_date_and_a_password_that_fails_later_are_said_in_the_row() {
    let at = setup("{}");
    at.add("old", &["a.example"]);
    let key = rcgen::KeyPair::generate().expect("a key");
    let mut params = rcgen::CertificateParams::default();
    params
        .distinguished_name
        .push(rcgen::DnType::CommonName, "old");
    params.not_before = rcgen::date_time_ymd(2000, 1, 1);
    params.not_after = rcgen::date_time_ymd(2001, 2, 3);
    let certificate = params.self_signed(&key).expect("signs");
    let mut text = pem("CERTIFICATE", certificate.der());
    text.push_str(&pem("PRIVATE KEY", &key.serialize_der()));
    at.input("old", "identity", &base64(text.as_bytes()))
        .expect("kept");
    assert_eq!(
        at.list()["identities"][0]["state"],
        "expired: its certificate ends 2001-02-03"
    );
    let tested = at.call("test", &json!({"name": "old"})).expect("answers");
    assert_eq!(tested["ok"], false);
    assert!(tested["problem"].as_str().expect("why").contains("expired"));

    at.add("corp", &["b.example"]);
    at.input("corp", "identity", &base64(&p12("alice", "first")))
        .expect("kept");
    at.input("corp", "password", "first").expect("kept");
    // A new file the kept password does not open says so in the row.
    at.input("corp", "identity", &base64(&p12("alice", "second")))
        .expect("kept: its password may come next");
    assert_eq!(
        at.list()["identities"][1]["state"],
        "the identity's password is wrong"
    );
}

#[test]
fn a_row_is_checked_and_its_answer_names_the_subject_and_the_end_date() {
    let at = setup("{}");
    at.add("corp", &["a.example"]);
    let waiting = at.call("test", &json!({"name": "corp"})).expect("answers");
    assert_eq!(waiting["ok"], false);
    assert_eq!(waiting["problem"], "waiting for its file");
    at.input("corp", "identity", &base64(&p12("alice", "")))
        .expect("kept");
    let tested = at.call("test", &json!({"name": "corp"})).expect("answers");
    assert_eq!(tested["ok"], true);
    let message = tested["message"].as_str().expect("a message");
    assert!(
        message.contains("Subject CN=alice") && message.contains("Ends 4096-01-01"),
        "{message}"
    );
}

#[test]
fn a_row_is_edited_in_place_and_removed_with_its_file_and_its_password() {
    let at = setup(r#"{"enabled": true}"#);
    at.add("corp", &["a.example"]);
    at.input("corp", "identity", &base64(&p12("alice", CANARY)))
        .expect("kept");
    at.input("corp", "password", CANARY).expect("kept");
    at.add("lab", &["10.1.2.3"]);

    at.call(
        "edit",
        &json!({"name": "corp", "kind": "identity", "hosts": ["b.example", "*.c.example"],
            "may_keep_at_destination": true}),
    )
    .expect("edited");
    let table = at.host.table();
    assert_eq!(table["identities"][0]["name"], "corp");
    assert_eq!(
        table["identities"][0]["hosts"],
        json!(["b.example", "*.c.example"])
    );
    assert_eq!(
        table["identities"][0]["password_secret"], "proxy_identity_corp_password",
        "an edit keeps what the row refers to"
    );
    assert_eq!(at.host.secret_ids().len(), 2, "its secrets stay");

    at.call("remove", &json!({"name": "corp"}))
        .expect("removed");
    assert_eq!(at.host.secret_ids(), Vec::<String>::new());
    assert_eq!(
        at.host.table()["identities"].as_array().map(Vec::len),
        Some(1)
    );
    at.call("remove", &json!({"name": "lab"})).expect("removed");
    assert_eq!(
        at.host.table(),
        json!({"enabled": true}),
        "the member goes with its last row and the rest of the table stays"
    );
    let (why, _) = at.refusal("remove", &json!({"name": "lab"}));
    assert_eq!(why, Refusal::Refused);
}

#[test]
fn a_key_that_may_not_read_secrets_does_not_change_where_an_identity_goes() {
    let at = setup(r#"{"enabled": true}"#);
    at.add("corp", &["a.example"]);
    at.input("corp", "identity", &base64(&p12("alice", CANARY)))
        .expect("kept");
    let (why, _) = at.refusal("edit", &json!({"name": "corp", "hosts": ["b.example"]}));
    assert_eq!(why, Refusal::Refused);
    assert_eq!(
        at.host.table()["identities"][0]["hosts"],
        json!(["a.example"])
    );
    at.call("edit", &json!({"name": "corp", "hosts": ["a.example"]}))
        .expect("nothing changed");
}

#[test]
fn an_entry_written_in_canoa_cfg_is_listed_and_checked_but_changed_only_there() {
    let at = setup(
        r#"{"enabled": true, "identities": [{"hosts": ["h.example"], "identity_secret": "by_hand"}]}"#,
    );
    let listed = at.list();
    let row = &listed["identities"][0];
    assert_eq!(row["name"], "canoa_cfg_1");
    assert_eq!(row["state"], "waiting for its file");
    assert!(row["details"].to_string().contains("Written in canoa.cfg"));
    for (method, params) in [
        ("edit", json!({"name": "canoa_cfg_1", "hosts": ["x"]})),
        ("remove", json!({"name": "canoa_cfg_1"})),
    ] {
        let (why, message) = at.refusal(method, &params);
        assert_eq!(why, Refusal::Refused, "{method}");
        assert!(message.contains("canoa.cfg"), "{message}");
    }
    let (why, _) = at.refusal(
        "input",
        &json!({"name": "canoa_cfg_1", "kind": "identity", "input": "identity", "value": "AAAA"}),
    );
    assert_eq!(why, Refusal::Refused);
    assert_eq!(
        at.host.table()["identities"][0],
        json!({"hosts": ["h.example"], "identity_secret": "by_hand"}),
        "the hand-written entry is untouched"
    );
}

#[test]
fn a_proxy_that_is_off_says_so_in_each_row_and_a_table_the_extension_cannot_read_is_refused_by_name()
 {
    let off = setup("{}");
    off.add("corp", &["a.example"]);
    assert!(
        off.list()["identities"][0]["details"]
            .to_string()
            .contains("The proxy is off")
    );
    let broken = setup(r#"{"surprise": true}"#);
    let (why, message) = broken.refusal("list", &json!({}));
    assert_eq!(why, Refusal::Refused);
    assert!(
        message.contains("[ext.proxy]") && message.contains("surprise"),
        "{message}"
    );
    let (why, _) = broken.refusal("nothing", &json!({}));
    assert_eq!(why, Refusal::NotFound);
}

#[test]
fn a_settings_table_with_two_rows_of_one_name_is_refused_by_the_extension() {
    let two = json!({"enabled": true, "identities": [
        {"name": "a", "hosts": ["x"], "identity_secret": "s1"},
        {"name": "a", "hosts": ["y"], "identity_secret": "s2"},
    ]});
    let refused = ProxyExtension
        .contribute(
            ContributeRequest::new("linux", "x86_64", value_of(&two)),
            &NoReach,
        )
        .expect_err("refused");
    assert!(refused.to_string().contains("used twice"), "{refused}");
}
