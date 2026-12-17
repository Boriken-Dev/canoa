//! `settings/section_input`: an input of a collection's row (a file of the person's device, something confidential) reaches the
//! section's own `input` method with the request the host verified, and with nothing the caller made up.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "a test names what it uses from std"
)]

use std::collections::BTreeSet;
use std::sync::Mutex;

use canoa::reach::HostReach;
use canoa::settings_section::{Collection, SectionInfo, SettingsSection};
use coqui_acp_api::guatiao::Provider;
use coqui_acp_api::guatiao::library::{ProviderError, Registry};
use serde_json::{Value, json};

use super::settings_sections::input;
use super::{BAD_PARAMS, Caller, NOT_FOUND, REFUSED};
use crate::settings_sections::SectionCatalog;

/// A passphrase no refusal or listing of the host may repeat.
const CANARY: &str = "canary-passphrase-3e91";

/// A section whose rows take inputs beside their forms.
#[derive(Default, Debug, Provider)]
#[provider(SettingsSection, id = "vault_section", crate = ::coqui_acp_api::guatiao)]
struct VaultSection;

impl SettingsSection for VaultSection {
    fn describe(&self) -> Result<SectionInfo, ProviderError> {
        let mut info = SectionInfo::new("vault", "Vault");
        let mut collection = Collection::new(
            "vault/list",
            "vault/add",
            "vault/remove",
            "items",
            "kinds",
            "kind",
        );
        collection.input = Some("vault/input".to_owned());
        info.collection = Some(collection);
        Ok(info)
    }

    fn read(&self, _: &dyn HostReach) -> Result<coqui_acp_api::guatiao::Value, ProviderError> {
        Ok(coqui_acp_api::guatiao::Value::from(
            coqui_acp_api::guatiao::Map::new(),
        ))
    }

    fn write(
        &self,
        _: coqui_acp_api::guatiao::Value,
        _: &dyn HostReach,
    ) -> Result<(), ProviderError> {
        Ok(())
    }
}

/// A section with a collection and no input method.
#[derive(Default, Debug, Provider)]
#[provider(SettingsSection, id = "plain_section", crate = ::coqui_acp_api::guatiao)]
struct PlainSection;

impl SettingsSection for PlainSection {
    fn describe(&self) -> Result<SectionInfo, ProviderError> {
        let mut info = SectionInfo::new("plain", "Plain");
        info.collection = Some(Collection::new(
            "plain/list",
            "plain/add",
            "plain/remove",
            "items",
            "kinds",
            "kind",
        ));
        Ok(info)
    }

    fn read(&self, _: &dyn HostReach) -> Result<coqui_acp_api::guatiao::Value, ProviderError> {
        Ok(coqui_acp_api::guatiao::Value::from(
            coqui_acp_api::guatiao::Map::new(),
        ))
    }

    fn write(
        &self,
        _: coqui_acp_api::guatiao::Value,
        _: &dyn HostReach,
    ) -> Result<(), ProviderError> {
        Ok(())
    }
}

mod library {
    use super::{PlainSection, VaultSection};

    coqui_acp_api::guatiao::local_providers!(
        id = "vault",
        version = "1.0.0",
        providers = [VaultSection, PlainSection]
    );
}

fn catalog() -> SectionCatalog {
    let mut registry = Registry::new(canoa::brand::PROGRAM, env!("CARGO_PKG_VERSION"));
    let loading = registry
        .register_local("vault", library::library)
        .expect("registers");
    assert!(loading.loaded().is_some());
    SectionCatalog::from_registries(vec![("vault".to_owned(), registry)])
}

fn key(id: &str) -> Caller {
    Caller::Peer {
        id: id.to_owned(),
        grants: BTreeSet::new(),
        own: false,
    }
}

/// What the stand-in service was asked, in order.
#[derive(Default)]
struct Asked(Mutex<Vec<(String, Value)>>);

impl Asked {
    fn call(&self, method: &str, params: &Value) -> Result<Value, (i32, String)> {
        self.0
            .lock()
            .expect("lock")
            .push((method.to_owned(), params.clone()));
        Ok(json!({"done": true}))
    }

    fn all(&self) -> Vec<(String, Value)> {
        self.0.lock().expect("lock").clone()
    }
}

fn params() -> Value {
    json!({"id": "vault", "name": "office", "kind": "identity", "input": "passphrase", "value": CANARY})
}

#[test]
fn an_input_reaches_the_sections_input_method_with_the_key_and_link_the_host_verified() {
    let asked = Asked::default();
    let answer = input(
        &catalog(),
        &key("sha256:aa"),
        Some(7),
        &params(),
        &|method, params| asked.call(method, params),
    )
    .expect("taken");
    assert_eq!(answer, json!({"done": true}));
    assert_eq!(
        asked.all(),
        [(
            "vault/input".to_owned(),
            json!({
                "name": "office",
                "kind": "identity",
                "input": "passphrase",
                "value": CANARY,
                "request": {"peer": "sha256:aa", "link": 7}
            })
        )]
    );
    // The application's own link is `owner`; a request on no link says none.
    let owner = Asked::default();
    input(
        &catalog(),
        &Caller::Owner,
        None,
        &params(),
        &|method, params| owner.call(method, params),
    )
    .expect("taken");
    assert_eq!(
        owner.all()[0].1["request"],
        json!({"peer": "owner"}),
        "{:?}",
        owner.all()
    );
}

#[test]
fn a_request_the_caller_makes_up_is_refused_and_nothing_is_asked_of_the_service() {
    let asked = Asked::default();
    let mut forged = params();
    forged["request"] = json!({"peer": "sha256:bb", "link": 1});
    let (code, why) = input(
        &catalog(),
        &key("sha256:aa"),
        Some(7),
        &forged,
        &|method, params| asked.call(method, params),
    )
    .expect_err("refused");
    assert_eq!(code, BAD_PARAMS, "{why}");
    assert!(!why.contains(CANARY), "{why}");
    assert!(asked.all().is_empty());
}

#[test]
fn a_section_with_no_input_method_and_a_section_nothing_names_are_refused_without_the_value() {
    let asked = Asked::default();
    let mut plain = params();
    plain["id"] = json!("plain");
    let (code, why) = input(
        &catalog(),
        &key("sha256:aa"),
        Some(7),
        &plain,
        &|method, params| asked.call(method, params),
    )
    .expect_err("none");
    assert_eq!(code, REFUSED, "{why}");
    assert!(!why.contains(CANARY), "{why}");
    let mut ghost = params();
    ghost["id"] = json!("ghost");
    let (code, why) = input(
        &catalog(),
        &key("sha256:aa"),
        Some(7),
        &ghost,
        &|method, params| asked.call(method, params),
    )
    .expect_err("none");
    assert_eq!(code, NOT_FOUND, "{why}");
    assert!(!why.contains(CANARY), "{why}");
    assert!(asked.all().is_empty());
}

#[test]
fn the_services_refusal_is_passed_on_in_its_words() {
    let (code, why) = input(
        &catalog(),
        &key("sha256:aa"),
        Some(7),
        &params(),
        &|_, _| {
            Err((
                REFUSED,
                "the passphrase does not open the identity".to_owned(),
            ))
        },
    )
    .expect_err("refused");
    assert_eq!(
        (code, why.as_str()),
        (REFUSED, "the passphrase does not open the identity")
    );
}

#[test]
fn the_sections_list_names_the_input_method_so_the_application_knows_where_a_kinds_inputs_go() {
    let listed = super::settings_sections::list(&catalog(), true, "");
    let vault = listed["sections"]
        .as_array()
        .expect("sections")
        .iter()
        .find(|each| each["id"] == "vault")
        .expect("vault");
    assert_eq!(vault["collection"]["input"], "vault/input", "{vault}");
}
