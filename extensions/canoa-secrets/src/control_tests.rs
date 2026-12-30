//! `secrets/*` as the host relays them: parameters read into structs that name the member that does not fit, the table `configure`
//! writes, and the answers.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "tests name what they use from std"
)]

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use canoa::connection_layer::{
    Answer, ControlCall, Keep, NearbyVault, Person, Refusal, Unlocking, Vault, VaultError,
};
use serde_json::{Map, Value, json};
use zeroize::Zeroizing;

use crate::control;

/// An entry as `configure` was given it: the name, and the table or none to remove it.
type Configured = (String, Option<Map<String, Value>>);

/// What the vault was asked, and what it answers.
#[derive(Default)]
struct Rec {
    configured: Mutex<Vec<Configured>>,
    kept: Mutex<Vec<(String, String, String, String)>>,
    unlocked: Mutex<Vec<(String, String, String)>>,
    locked: bool,
    /// There is no store yet: the password makes it.
    not_made: bool,
}

impl Vault for Rec {
    fn max_wait(&self) -> Duration {
        Duration::from_secs(1)
    }
    fn keeps(&self) -> Vec<Keep> {
        Vec::new()
    }
    fn recall(&self, _: &str, _: &str) -> Option<Zeroizing<Vec<u8>>> {
        None
    }
    fn remember(&self, _: Option<&str>, _: &str, _: &[u8], _: &str) -> Result<(), String> {
        Ok(())
    }
    fn end_session(&self, _: &str) {}
    fn list(&self) -> Value {
        json!({"secrets": [], "keeps": []})
    }
    fn providers(&self) -> Value {
        json!({"providers": [], "entries": []})
    }
    fn configure(&self, name: &str, table: Option<Map<String, Value>>) -> Result<(), String> {
        self.configured
            .lock()
            .expect("lock")
            .push((name.to_owned(), table));
        Ok(())
    }
    fn nearby(&self, wait: Option<Duration>) -> Result<Vec<NearbyVault>, String> {
        let waited = wait.map_or_else(|| "usual".to_owned(), |wait| wait.as_secs().to_string());
        if waited == "9" {
            return Err("no network".to_owned());
        }
        Ok(vec![NearbyVault {
            provider: "far".to_owned(),
            name: "desk".to_owned(),
            settings: [("waited".to_owned(), waited)].into(),
        }])
    }
    fn look_nearby(&self, always: bool) -> Result<(), String> {
        let told = ("look_nearby".to_owned(), String::new(), always.to_string());
        self.unlocked.lock().expect("lock").push(told);
        Ok(())
    }
    fn reveal(&self, provider: &str, name: &str) -> Result<Option<Zeroizing<String>>, String> {
        Ok((provider == "vault" && name == "api-token")
            .then(|| Zeroizing::new("tok-example-1".to_owned())))
    }
    fn forget(&self, _: &str, name: &str) -> Result<bool, String> {
        Ok(name == "api-token")
    }
    fn set_form(&self, _: &str) -> Result<String, VaultError> {
        Ok(r#"{"type":"object"}"#.to_owned())
    }
    fn set(&self, provider: &str, name: &str, value: &[u8], keep: &str) -> Result<(), String> {
        self.kept.lock().expect("lock").push((
            provider.to_owned(),
            name.to_owned(),
            String::from_utf8_lossy(value).into_owned(),
            keep.to_owned(),
        ));
        Ok(())
    }
    fn unlock(&self, provider: &str) -> Result<Unlocking, VaultError> {
        if self.not_made {
            Ok(Unlocking::Making(r#"{"type":"object"}"#.to_owned()))
        } else if self.locked {
            Ok(Unlocking::Password(r#"{"type":"object"}"#.to_owned()))
        } else if provider == "safe" {
            Ok(Unlocking::Done)
        } else {
            Err(VaultError::NotFound(format!(
                "{provider} is not a provider entry that can be locked"
            )))
        }
    }
    fn unlock_typed(&self, provider: &str, secret: &str, keep: &str) -> Result<(), String> {
        self.unlocked.lock().expect("lock").push((
            provider.to_owned(),
            secret.to_owned(),
            keep.to_owned(),
        ));
        Ok(())
    }
}

/// A person who answers every form with `plain` and `secrets`.
struct Answers {
    plain: Map<String, Value>,
    secrets: Vec<(&'static str, &'static str)>,
}

impl Person for Answers {
    fn ask(&self, _: &str, _: &str, _: Duration) -> Result<Answer, String> {
        Ok(Answer {
            plain: self.plain.clone(),
            secrets: self
                .secrets
                .iter()
                .map(|(key, value)| ((*key).to_owned(), Zeroizing::new((*value).to_owned())))
                .collect::<BTreeMap<_, _>>(),
        })
    }
    fn wait(&self) -> Duration {
        Duration::from_secs(1)
    }
}

fn run(
    vault: &Arc<Rec>,
    person: Option<&dyn Person>,
    method: &str,
    params: &Value,
) -> (Option<Value>, Option<Refusal>, String) {
    let dynamic: Arc<dyn Vault> = Arc::clone(vault) as Arc<dyn Vault>;
    let reply = control::run(
        &dynamic,
        person,
        &ControlCall::new(method, params.to_string()),
    );
    (
        reply
            .result
            .map(|text| serde_json::from_str(&text).expect("JSON")),
        reply.refusal,
        reply.message.unwrap_or_default(),
    )
}

#[test]
fn a_wrong_typed_parameter_is_refused_naming_the_member() {
    let vault = Arc::new(Rec::default());
    for (method, params, member) in [
        ("configure", json!({"name": 4, "provider": "x"}), "name"),
        (
            "configure",
            json!({"name": "a", "provider": "x", "settings": 7}),
            "settings",
        ),
        (
            "configure",
            json!({"name": "a", "provider": "x", "from": "other"}),
            "from",
        ),
        ("configure", json!({"name": "a", "remove": "yes"}), "remove"),
        (
            "configure",
            json!({"name": "a", "provider": "x", "unlock_with": 3}),
            "unlock_with",
        ),
        ("reveal", json!({"provider": "vault", "name": 3}), "name"),
        (
            "forget",
            json!({"provider": ["vault"], "name": "n"}),
            "provider",
        ),
        ("unlock", json!({"provider": 9}), "provider"),
    ] {
        let (result, refusal, message) = run(&vault, None, method, &params);
        assert!(result.is_none(), "{method} {params}");
        assert_eq!(
            refusal,
            Some(Refusal::BadParams),
            "{method} {params}: {message}"
        );
        assert!(message.contains(member), "{method} {params}: {message}");
        assert!(message.contains(method), "{method} names itself: {message}");
    }
    assert!(vault.configured.lock().expect("lock").is_empty());
}

#[test]
fn a_name_that_is_missing_or_empty_is_text_that_was_asked_for() {
    let vault = Arc::new(Rec::default());
    for (method, params) in [
        ("configure", json!({"provider": "x"})),
        ("configure", json!({"name": "", "provider": "x"})),
        ("configure", json!({"name": "a"})),
        ("reveal", json!({"provider": "", "name": "n"})),
        ("forget", json!({"name": "n"})),
        ("unlock", json!({})),
    ] {
        let (_, refusal, message) = run(&vault, None, method, &params);
        assert_eq!(refusal, Some(Refusal::BadParams), "{method} {params}");
        assert!(message.ends_with("is text"), "{method} {params}: {message}");
    }
}

#[test]
fn configure_writes_the_provider_its_keep_its_settings_and_where_a_secret_is_taken_from() {
    let vault = Arc::new(Rec::default());
    let (result, refusal, message) = run(
        &vault,
        None,
        "configure",
        &json!({
            "name": "work", "provider": "vault", "keep": "session",
            "settings": {"address": "https://vault.example.test", "retries": 3},
            "from": {"token": {"entry": "os", "name": "vault-token"}},
            "unlock_with": "os:unlock",
        }),
    );
    assert_eq!(refusal, None, "{message}");
    assert_eq!(
        result,
        Some(json!({"name": "work", "saved": true, "removed": false}))
    );
    let configured = vault.configured.lock().expect("lock");
    assert_eq!(configured.len(), 1);
    assert_eq!(configured[0].0, "work");
    assert_eq!(
        configured[0].1,
        json!({
            "provider": "vault", "keep": "session",
            "address": "https://vault.example.test", "retries": 3,
            "from": {"token": {"entry": "os", "name": "vault-token"}},
            "unlock_with": "os:unlock",
        })
        .as_object()
        .cloned()
    );
    drop(configured);
    let (result, _, _) = run(
        &vault,
        None,
        "configure",
        &json!({"name": "work", "remove": true}),
    );
    assert_eq!(
        result,
        Some(json!({"name": "work", "saved": false, "removed": true}))
    );
    let configured = vault.configured.lock().expect("lock");
    assert_eq!(configured[1], ("work".to_owned(), None));
    drop(configured);
    run(
        &vault,
        None,
        "configure",
        &json!({"name": "bare", "provider": "os"}),
    );
    let configured = vault.configured.lock().expect("lock");
    assert_eq!(
        configured[2].1,
        json!({"provider": "os"}).as_object().cloned(),
        "nothing that was not given is written"
    );
}

#[test]
fn a_look_at_the_network_is_as_long_as_asked_and_a_failure_is_said() {
    let vault = Arc::new(Rec::default());
    let near = |waited: &str| json!({"nearby": [{"provider": "far", "name": "desk", "settings": {"waited": waited}}]});
    let look = |params: Value| run(&vault, None, "nearby", &params);
    assert_eq!(look(json!({})).0, Some(near("usual")));
    assert_eq!(look(json!({"seconds": 5})).0, Some(near("5")));
    let failed = look(json!({"seconds": 9}));
    assert_eq!(failed.1, Some(Refusal::Refused));
    assert_eq!(failed.2, "no network");
    assert_eq!(look(json!({"seconds": "soon"})).1, Some(Refusal::BadParams));
}

#[test]
fn whether_each_setup_looks_is_set_by_a_word_that_is_given() {
    let vault = Arc::new(Rec::default());
    let set = |params: Value| run(&vault, None, "look_nearby", &params);
    assert_eq!(
        set(json!({"always": true})).0,
        Some(json!({"always": true}))
    );
    assert_eq!(
        set(json!({"always": false})).0,
        Some(json!({"always": false}))
    );
    let missing = set(json!({}));
    assert_eq!(missing.1, Some(Refusal::BadParams));
    assert_eq!(missing.2, "always is true or false");
    let told = vault.unlocked.lock().expect("lock");
    let told: Vec<&str> = told.iter().map(|each| each.2.as_str()).collect();
    assert_eq!(told, ["true", "false"]);
}

#[test]
fn reveal_forget_and_the_lists_answer_what_they_always_did() {
    let vault = Arc::new(Rec::default());
    assert_eq!(
        run(
            &vault,
            None,
            "reveal",
            &json!({"provider": "vault", "name": "api-token"})
        )
        .0,
        Some(json!({"value": "tok-example-1"}))
    );
    let (result, refusal, message) = run(
        &vault,
        None,
        "reveal",
        &json!({"provider": "vault", "name": "other"}),
    );
    assert_eq!((result, refusal), (None, Some(Refusal::NotFound)));
    assert_eq!(message, "vault holds no secret called other");
    assert_eq!(
        run(
            &vault,
            None,
            "forget",
            &json!({"provider": "vault", "name": "api-token"})
        )
        .0,
        Some(json!({"forgot": true}))
    );
    assert_eq!(
        run(&vault, None, "list", &json!({})).0,
        Some(json!({"secrets": [], "keeps": []}))
    );
    assert_eq!(
        run(&vault, None, "providers", &json!({})).0,
        Some(json!({"providers": [], "entries": []}))
    );
    assert_eq!(
        run(&vault, None, "nothing", &json!({})).1,
        Some(Refusal::NoMethod)
    );
}

#[test]
fn a_store_is_made_only_by_a_password_typed_the_same_twice() {
    let vault = Arc::new(Rec {
        not_made: true,
        ..Rec::default()
    });
    let typed = |secrets| Answers {
        plain: Map::new(),
        secrets,
    };
    for secrets in [
        vec![("secret", "typed-pass-1"), ("again", "typed-pass-2")],
        vec![("secret", "typed-pass-1")],
    ] {
        let person = typed(secrets);
        let (done, refusal, why) = run(
            &vault,
            Some(&person),
            "unlock",
            &json!({"provider": "safe"}),
        );
        assert!(done.is_none() && refusal.is_some());
        assert!(
            why.contains("not the same") && !why.contains("typed-pass"),
            "{why}"
        );
    }
    assert!(vault.unlocked.lock().expect("lock").is_empty());
    let person = typed(vec![("secret", "typed-pass-1"), ("again", "typed-pass-1")]);
    assert_eq!(
        run(
            &vault,
            Some(&person),
            "unlock",
            &json!({"provider": "safe"})
        )
        .0,
        Some(json!({"unlocked": true}))
    );
    assert_eq!(vault.unlocked.lock().expect("lock")[0].1, "typed-pass-1");
}

#[test]
fn set_and_unlock_keep_what_the_person_typed_as_they_chose() {
    let vault = Arc::new(Rec::default());
    let person = Answers {
        plain: json!({"keep": "once"})
            .as_object()
            .cloned()
            .expect("object"),
        secrets: vec![("value", "typed-value-1"), ("secret", "typed-pass-1")],
    };
    assert_eq!(
        run(
            &vault,
            Some(&person),
            "set",
            &json!({"provider": "vault", "name": "api-token"})
        )
        .0,
        Some(json!({"set": true}))
    );
    assert_eq!(
        vault.kept.lock().expect("lock")[0],
        (
            "vault".to_owned(),
            "api-token".to_owned(),
            "typed-value-1".to_owned(),
            "once".to_owned()
        )
    );
    assert_eq!(
        run(
            &vault,
            Some(&person),
            "unlock",
            &json!({"provider": "safe"})
        )
        .0,
        Some(json!({"unlocked": true})),
        "an entry that opens with what the host holds asks nothing"
    );
    let locked = Arc::new(Rec {
        locked: true,
        ..Rec::default()
    });
    let bare = Answers {
        plain: Map::new(),
        secrets: vec![("secret", "typed-pass-1")],
    };
    assert_eq!(
        run(&locked, Some(&bare), "unlock", &json!({"provider": "safe"})).0,
        Some(json!({"unlocked": true}))
    );
    assert_eq!(
        locked.unlocked.lock().expect("lock")[0],
        (
            "safe".to_owned(),
            "typed-pass-1".to_owned(),
            "session".to_owned()
        ),
        "a form that does not say is kept for the session"
    );
    let (_, refusal, message) = run(
        &vault,
        None,
        "set",
        &json!({"provider": "vault", "name": "n"}),
    );
    assert_eq!(refusal, Some(Refusal::Refused));
    assert!(message.contains("cannot ask"), "{message}");
}

/// A person who records the title and the form each question was put with, and answers the value and the password.
#[derive(Default)]
struct Records {
    asked: Mutex<Vec<(String, String)>>,
}

impl Person for Records {
    fn ask(&self, title: &str, schema: &str, _: Duration) -> Result<Answer, String> {
        self.asked
            .lock()
            .expect("lock")
            .push((title.to_owned(), schema.to_owned()));
        Ok(Answer {
            plain: Map::new(),
            secrets: [("value", "v-1"), ("secret", "p-1")]
                .into_iter()
                .map(|(key, value)| (key.to_owned(), Zeroizing::new(value.to_owned())))
                .collect(),
        })
    }
    fn wait(&self) -> Duration {
        Duration::from_secs(1)
    }
}

/// The form the host writes for a typed value and for a password, with the keeps it offers.
const FORM: &str = r#"{"type":"object","properties":{
    "value":{"type":"string","title":"Value"},
    "_keep":{"type":"string","title":"Keep it","default":"session",
        "oneOf":[{"const":"session","title":"This session"},{"const":"once","title":"This once"}]}}}"#;

#[derive(Default)]
struct Forms(Rec);

impl Vault for Forms {
    fn max_wait(&self) -> Duration {
        self.0.max_wait()
    }
    fn keeps(&self) -> Vec<Keep> {
        Vec::new()
    }
    fn recall(&self, _: &str, _: &str) -> Option<Zeroizing<Vec<u8>>> {
        None
    }
    fn remember(&self, _: Option<&str>, _: &str, _: &[u8], _: &str) -> Result<(), String> {
        Ok(())
    }
    fn end_session(&self, _: &str) {}
    fn list(&self) -> Value {
        json!({})
    }
    fn providers(&self) -> Value {
        json!({})
    }
    fn configure(&self, _: &str, _: Option<Map<String, Value>>) -> Result<(), String> {
        Ok(())
    }
    fn nearby(&self, _: Option<Duration>) -> Result<Vec<NearbyVault>, String> {
        Ok(Vec::new())
    }
    fn look_nearby(&self, _: bool) -> Result<(), String> {
        Ok(())
    }
    fn reveal(&self, _: &str, _: &str) -> Result<Option<Zeroizing<String>>, String> {
        Ok(None)
    }
    fn forget(&self, _: &str, _: &str) -> Result<bool, String> {
        Ok(false)
    }
    fn set_form(&self, _: &str) -> Result<String, VaultError> {
        Ok(FORM.to_owned())
    }
    fn set(&self, _: &str, _: &str, _: &[u8], _: &str) -> Result<(), String> {
        Ok(())
    }
    fn unlock(&self, _: &str) -> Result<Unlocking, VaultError> {
        Ok(Unlocking::Password(FORM.replace("Value", "Password")))
    }
    fn unlock_typed(&self, _: &str, _: &str, _: &str) -> Result<(), String> {
        Ok(())
    }
}

fn questions(language: Option<&str>, method: &str) -> (String, Value) {
    let vault: Arc<dyn Vault> = Arc::new(Forms::default());
    let person = Records::default();
    let mut params = json!({"provider": "vault", "name": "api-token"});
    if let Some(language) = language {
        params["language"] = json!(language);
    }
    let reply = control::run(
        &vault,
        Some(&person),
        &ControlCall::new(method, params.to_string()),
    );
    assert!(reply.refusal.is_none(), "{:?}", reply.message);
    let asked = person.asked.lock().expect("lock");
    let (title, schema) = asked.first().expect("a question").clone();
    (title, serde_json::from_str(&schema).expect("JSON"))
}

#[test]
fn a_form_is_put_in_the_language_the_call_names_and_in_english_when_none_is_known() {
    let (title, form) = questions(Some("es"), "set");
    assert_eq!(title, "Definir el secreto api-token en vault");
    assert_eq!(form["properties"]["value"]["title"], "Valor");
    assert_eq!(form["properties"]["_keep"]["title"], "Conservarlo");
    assert_eq!(
        form["properties"]["_keep"]["oneOf"][1]["title"],
        "Solo esta vez"
    );
    assert_eq!(form["properties"]["_keep"]["oneOf"][1]["const"], "once");
    assert_eq!(form["properties"]["_keep"]["default"], "session");

    let (title, form) = questions(Some("es-PR"), "unlock");
    assert_eq!(title, "Desbloquear vault");
    assert_eq!(form["properties"]["value"]["title"], "Contraseña");

    let (english_title, english_form) = questions(Some("en"), "set");
    assert_eq!(english_title, "Set the secret api-token in vault");
    assert_eq!(english_form["properties"]["value"]["title"], "Value");
    for unknown in [None, Some("xx"), Some("")] {
        assert_eq!(
            questions(unknown, "set"),
            (english_title.clone(), english_form.clone()),
            "{unknown:?}"
        );
    }
}

#[test]
fn every_text_of_the_forms_the_host_writes_has_a_spanish_word() {
    let (title, form) = questions(Some("es"), "set");
    let (english, _) = questions(None, "set");
    assert_ne!(title, english);
    let said = canoa::texts::table(&canoa::texts::in_language("es", crate::SPANISH), "es")
        .cloned()
        .expect("a Spanish table");
    let unsaid: Vec<String> = canoa::texts::shown(&serde_json::from_str(FORM).expect("JSON"))
        .into_iter()
        .filter(|text| canoa::texts::said(&said, text).is_none())
        .collect();
    assert!(unsaid.is_empty(), "no Spanish word for {unsaid:?}");
    assert!(
        canoa::texts::shown(&form)
            .iter()
            .all(|text| !text.is_empty()),
        "{form}"
    );
}
