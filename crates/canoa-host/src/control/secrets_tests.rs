//! `secrets/*` against the control channel, answered by the `canoa-secrets` library the host carries: who may ask, what the list holds (never a value), the value on request, forgetting, and a
//! secret typed into a form sealed to the key that asked.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "tests name what they use from std"
)]

use std::sync::atomic::AtomicBool;

use cabuya::auth::{Identity, Method};
use coqui_acp::secret::{
    DEFAULT_LIFETIME, LinkKey, LinkRole, Method as WireMethod, Prover, RequestParams, RequestReply,
    Verifier,
};
use coqui_peer::storage::Folder;

use super::*;
use crate::delegate::BridgeCommand;
use crate::layers::{HostLayers, Layers};
use crate::secrets::Hub;
use crate::secrets::seam::Seam;

/// A made-up value no real secret looks like, so a leak is found by its text.
const VALUE: &str = "zq9-not-a-real-secret-7f3a";

struct Rig {
    control: Control,
    hub: Arc<Hub>,
    layers: Arc<Layers>,
    dir: std::path::PathBuf,
}

impl Drop for Rig {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn rig(name: &str) -> Rig {
    rig_in(name, false).0
}

/// The files of a host whose only canoa.cfg is the one at `config`.
fn files_of(config: &std::path::Path) -> Arc<Files> {
    Arc::new(Files::new(
        None,
        Vec::new(),
        Some(config.to_path_buf()),
        None,
        UploadLimits::default(),
    ))
}

/// A rig, and where its canoa.cfg is when it has one for the vault to read `[secrets]` from and `secrets/configure` to write.
fn rig_in(name: &str, with_config: bool) -> (Rig, std::path::PathBuf) {
    let dir = std::env::temp_dir().join(format!(
        "canoa-secrets-control-{name}-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("a directory");
    let store = Arc::new(TrustStore::open(Folder::at(&dir)));
    let host = Identity::generate(Method::WebCrypto).expect("a key");
    let hub = Hub::new(&host, &store);
    let config = dir.join("canoa.cfg");
    let files = if with_config {
        std::fs::write(&config, "").expect("a canoa.cfg");
        hub.vault().configure(
            crate::secrets::catalog::Catalog::built_in_in(&dir),
            crate::secrets::settings::source_of(files_of(&config)),
        );
        files_of(&config)
    } else {
        Arc::new(Files::default())
    };
    // The library the host carries answers `secrets/*`: the layers are the real ones, over the real vault.
    let layers = Arc::new(Layers::new(HostLayers::new(
        Arc::clone(&hub),
        Seam::new(Arc::clone(hub.vault()), Arc::clone(&files)),
        BridgeCommand::new(std::path::Path::new("canoa"), &[]),
        crate::control::providers::registries_of(None),
    )));
    let control = Control::open(
        None,
        DEFAULT_MAX_RECORDS,
        DEFAULT_MAX_RECORD_BYTES,
        Vec::new(),
    )
    .expect("opens")
    .with_sealer(Sealer::new(Arc::clone(&hub), Duration::from_secs(20)))
    .with_files(files)
    .with_layers(Arc::clone(&layers));
    (
        Rig {
            control,
            hub,
            layers,
            dir,
        },
        config,
    )
}

fn ask(control: &Control, caller: &Caller, method: &str, params: Value) -> Value {
    let line =
        serde_json::to_vec(&json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params}))
            .expect("encodes");
    let answer = control.handle(caller, &line).expect("answered");
    serde_json::from_slice(&answer).expect("JSON")
}

fn peer(grants: &[Grant]) -> Caller {
    Caller::Peer {
        id: "sha256:aa".to_owned(),
        grants: grants.iter().copied().collect(),
        own: false,
    }
}

#[test]
fn a_key_with_no_secrets_grant_reaches_none_of_the_methods_and_the_owner_all_of_them() {
    let rig = rig("grant");
    let denied = peer(&[Grant::ConfigRead, Grant::Accounts, Grant::ServicesSetup]);
    for method in [
        "secrets/providers",
        "secrets/list",
        "secrets/reveal",
        "secrets/forget",
        "secrets/configure",
        "secrets/nearby",
        "secrets/look_nearby",
    ] {
        let answer = ask(
            &rig.control,
            &denied,
            method,
            json!({"provider": "form", "name": "x"}),
        );
        assert_eq!(answer["error"]["code"], DENIED, "{method}: {answer}");
        let allowed = ask(
            &rig.control,
            &Caller::Owner,
            method,
            json!({"provider": "form", "name": "x"}),
        );
        assert_ne!(allowed["error"]["code"], DENIED, "{method}: {allowed}");
    }
    // It is not among what a key is given unless canoa.cfg names it.
    assert!(!crate::config::NativeConfig::default_control().contains(&Grant::Secrets));
    assert_eq!(Grant::named("secrets"), Some(Grant::Secrets));
    let granted = ask(
        &rig.control,
        &peer(&[Grant::Secrets]),
        "host/grants",
        json!({}),
    );
    assert_eq!(granted["result"]["grants"], json!(["secrets"]));
}

#[test]
fn a_host_without_the_extension_has_no_secret_methods_and_reports_no_vaults() {
    // No layers at all, and layers whose libraries offer no secrets: either way the methods are not the host's.
    let none = Control::open(
        None,
        DEFAULT_MAX_RECORDS,
        DEFAULT_MAX_RECORD_BYTES,
        Vec::new(),
    )
    .expect("opens");
    let empty = Control::open(
        None,
        DEFAULT_MAX_RECORDS,
        DEFAULT_MAX_RECORD_BYTES,
        Vec::new(),
    )
    .expect("opens");
    let dir = std::env::temp_dir().join(format!("canoa-no-secrets-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("a directory");
    let store = Arc::new(TrustStore::open(Folder::at(&dir)));
    let host = Identity::generate(Method::WebCrypto).expect("a key");
    let hub = Hub::new(&host, &store);
    let layers = Arc::new(Layers::new(HostLayers::new(
        Arc::clone(&hub),
        Seam::new(Arc::clone(hub.vault()), Arc::new(Files::default())),
        BridgeCommand::new(std::path::Path::new("canoa"), &[]),
        vec![Arc::new(coqui_acp_api::guatiao::library::Registry::new(
            "canoa", "0.0.0",
        ))],
    )));
    assert!(!layers.any());
    let empty = empty.with_layers(layers);
    for control in [&none, &empty] {
        for method in [
            "secrets/list",
            "secrets/providers",
            "secrets/reveal",
            "secrets/set",
            "secrets/unlock",
        ] {
            let answer = ask(control, &Caller::Owner, method, json!({}));
            assert_eq!(answer["error"]["code"], NO_METHOD, "{method}: {answer}");
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_list_names_where_each_secret_is_kept_and_what_it_is_called_and_never_what_it_is() {
    let rig = rig("list");
    let vault = rig.hub.vault();
    vault
        .remember(None, "api_key", VALUE.as_bytes(), "close")
        .expect("kept");
    vault
        .remember(Some("s1"), "mine", VALUE.as_bytes(), "15m")
        .expect("kept");
    let listed = ask(&rig.control, &Caller::Owner, "secrets/list", json!({}));
    let rows = listed["result"]["secrets"].as_array().expect("rows");
    assert_eq!(rows.len(), 2, "{listed}");
    let api = rows
        .iter()
        .find(|row| row["name"] == "api_key")
        .expect("api_key");
    assert_eq!(
        (api["provider"].as_str(), api["kept"].as_str()),
        (Some("form"), Some("process"))
    );
    assert!(api["expires_in"].is_null());
    let mine = rows.iter().find(|row| row["name"] == "mine").expect("mine");
    assert_eq!(mine["expires_in"], 900);
    assert!(
        !listed.to_string().contains("zq9"),
        "a value is in the list: {listed}"
    );
    // The ways to keep what is typed come with it, for the app's own form.
    assert_eq!(listed["result"]["keeps"][0]["id"], "session");
    let providers = ask(&rig.control, &Caller::Owner, "secrets/providers", json!({}));
    let ids: Vec<&str> = providers["result"]["providers"]
        .as_array()
        .expect("providers")
        .iter()
        .filter_map(|provider| provider["id"].as_str())
        .collect();
    assert_eq!(ids, ["file", "form", "system"]);
    let names: Vec<&str> = providers["result"]["entries"]
        .as_array()
        .expect("entries")
        .iter()
        .filter_map(|entry| entry["name"].as_str())
        .collect();
    assert_eq!(names, ["file", "form", "system"]);
    assert!(!providers.to_string().contains("zq9"));
}

#[test]
fn a_secret_is_shown_when_asked_for_by_name_and_forgotten_when_told_to() {
    let rig = rig("reveal");
    rig.hub
        .vault()
        .remember(None, "api_key", VALUE.as_bytes(), "close")
        .expect("kept");
    let shown = ask(
        &rig.control,
        &Caller::Owner,
        "secrets/reveal",
        json!({"provider": "form", "name": "api_key"}),
    );
    assert_eq!(shown["result"]["value"], VALUE);
    // A name another provider holds is not this provider's.
    let other = ask(
        &rig.control,
        &Caller::Owner,
        "secrets/reveal",
        json!({"provider": "system", "name": "api_key"}),
    );
    assert_eq!(other["error"]["code"], NOT_FOUND, "{other}");
    let forgot = ask(
        &rig.control,
        &Caller::Owner,
        "secrets/forget",
        json!({"provider": "form", "name": "api_key"}),
    );
    assert_eq!(forgot["result"], json!({"forgot": true}));
    let after = ask(
        &rig.control,
        &Caller::Owner,
        "secrets/reveal",
        json!({"provider": "form", "name": "api_key"}),
    );
    assert_eq!(after["error"]["code"], NOT_FOUND, "{after}");
    assert!(
        ask(&rig.control, &Caller::Owner, "secrets/list", json!({}))["result"]["secrets"]
            .as_array()
            .is_some_and(Vec::is_empty)
    );
    for params in [
        json!({}),
        json!({"provider": "form"}),
        json!({"provider": "form", "name": "a\nb"}),
    ] {
        let bad = ask(&rig.control, &Caller::Owner, "secrets/reveal", params);
        assert_eq!(bad["error"]["code"], BAD_PARAMS, "{bad}");
    }
}

#[test]
fn a_saved_notification_token_is_shown_as_the_token_alone() {
    const CONFIG: &str = "[secrets]\naccounts = \"file\"\n";
    let (rig, path) = rig_in("saved-token", true);
    std::fs::write(&path, CONFIG).expect("written");
    let home = path.parent().expect("a folder");
    let config = crate::config::Config::from_str_in(CONFIG, home).expect("a configuration");
    rig.hub.vault().set_home(home);
    let server = std::collections::BTreeMap::from([("provider".to_owned(), "ntfy".to_owned())]);
    super::settings_sections::Keeper::new(&config, Some(home))
        .put_for("notifiers/phone/token", VALUE, &server)
        .expect("kept");
    let shown = ask(
        &rig.control,
        &Caller::Owner,
        "secrets/reveal",
        json!({"provider": "file", "name": "notifiers/phone/token"}),
    );
    assert_eq!(shown["result"]["value"], VALUE, "{shown}");
}

/// The person's app answering the form the host put on `client`: sealed under the link's secret, with `value` typed and `keep` chosen.
fn app_answers(hub: &Hub, request: &Value, plain: &str, value: Option<&str>) -> Value {
    app_answers_field(hub, request, plain, "value", value)
}

/// The same for a form whose secret field is called `field`.
fn app_answers_field(
    hub: &Hub,
    request: &Value,
    plain: &str,
    field: &str,
    value: Option<&str>,
) -> Value {
    let key = LinkKey::derive(&*hub.link_secret().expect("a link secret")).expect("a key");
    let verifier = Verifier::builder(key.identity(LinkRole::App))
        .link(&key, LinkRole::App)
        .expect("the app's side")
        .build();
    let prover = Prover::linked(&key, LinkRole::App);
    let params = RequestParams::from_value(&request["params"]).expect("a request of the extension");
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("a clock")
        .as_secs();
    let collector = verifier
        .collector(
            &key.identity(LinkRole::Host),
            WireMethod::Request,
            &params.context,
            &params.recipient,
            now,
        )
        .expect("a collector");
    let mut sealed = std::collections::BTreeMap::new();
    if let Some(value) = value {
        sealed.insert(
            field.to_owned(),
            collector.seal(field, value).expect("sealed"),
        );
    }
    let auth = collector
        .authenticate(&prover, plain, &sealed, now, DEFAULT_LIFETIME)
        .expect("bound to the request");
    let reply = RequestReply::Accept {
        plain: plain.to_owned(),
        sealed,
        auth,
    };
    json!({"jsonrpc": "2.0", "id": request["id"], "result": reply.to_value()})
}

/// Runs `secrets/set` on a link of its own, and answers its form with `answer`; the line the host ends with, and every line it sent first.
fn set_through(
    rig: &Rig,
    params: &Value,
    answer: impl FnOnce(&Value) -> Option<Value>,
) -> (Value, Vec<String>) {
    let (client, host) = crate::local::pair(1 << 20, Arc::new(AtomicBool::new(false)));
    let request = json!({"jsonrpc": "2.0", "id": 7, "method": "secrets/set", "params": params});
    let asker = rig.hub.asker_of(None);
    let mut sent = Vec::new();
    let ended = std::thread::scope(|scope| {
        let worker = scope.spawn(|| {
            rig.layers.control_asking(
                &request,
                asker.as_ref(),
                Duration::from_secs(20),
                &host,
                &|_| None,
            )
        });
        let line = client.receive(Some(Duration::from_secs(10)));
        if let Ok(Some(line)) = line {
            sent.push(String::from_utf8_lossy(&line).into_owned());
            let asked: Value = serde_json::from_slice(&line).expect("JSON");
            if let Some(reply) = answer(&asked) {
                client.send(reply.to_string().as_bytes()).expect("sent");
            } else {
                client.close();
            }
        }
        worker.join().expect("the call ended")
    });
    (serde_json::from_slice(&ended).expect("JSON"), sent)
}

#[test]
fn a_secret_set_by_a_person_who_speaks_spanish_puts_a_form_in_spanish_and_english_otherwise() {
    let ask_in = |language: Option<&str>| {
        let rig = rig("set_in");
        let mut params = json!({"provider": "form", "name": "deploy_token"});
        if let Some(language) = language {
            params["language"] = json!(language);
        }
        let mut form = None;
        let (ended, _) = set_through(&rig, &params, |asked| {
            form = Some((
                asked["params"]["message"].as_str().unwrap_or("").to_owned(),
                asked["params"]["schema"].as_str().unwrap_or("").to_owned(),
            ));
            Some(app_answers(
                &rig.hub,
                asked,
                r#"{"keep":"close"}"#,
                Some(VALUE),
            ))
        });
        assert_eq!(ended["result"], json!({"set": true}), "{ended}");
        form.expect("the form was put")
    };
    let (message, schema) = ask_in(Some("es"));
    assert!(
        message.contains("Definir el secreto deploy_token"),
        "{message}"
    );
    assert!(
        schema.contains("Valor") && schema.contains("Hasta que Canoa se cierre"),
        "{schema}"
    );
    assert!(
        schema.contains("\"keep\""),
        "ids stay as they are: {schema}"
    );
    for unknown in [None, Some("xx")] {
        let (message, schema) = ask_in(unknown);
        assert!(message.contains("Set the secret deploy_token"), "{message}");
        assert!(
            schema.contains("Until Canoa closes") && !schema.contains("Valor"),
            "{schema}"
        );
    }
}

#[test]
fn a_secret_set_is_typed_into_a_form_sealed_to_the_key_that_asked_and_kept_as_chosen() {
    let rig = rig("set");
    let (ended, sent) = set_through(
        &rig,
        &json!({"provider": "form", "name": "deploy_token"}),
        |asked| {
            assert_eq!(asked["method"], "_coqui_acp/secret_request");
            let schema = asked["params"]["schema"].as_str().expect("a schema");
            assert!(
                schema.contains("\"value\"") && schema.contains("Until Canoa closes"),
                "{schema}"
            );
            assert!(
                asked["params"]["message"]
                    .as_str()
                    .is_some_and(|text| text.contains("deploy_token")),
                "{asked}"
            );
            Some(app_answers(
                &rig.hub,
                asked,
                r#"{"keep":"close"}"#,
                Some(VALUE),
            ))
        },
    );
    assert_eq!(ended["result"], json!({"set": true}), "{ended}");
    assert_eq!(ended["id"], 7);
    // The host sent nothing that holds the value, and the value is in the vault as chosen.
    assert!(!sent.join("\n").contains(VALUE));
    assert!(!ended.to_string().contains(VALUE));
    let shown = ask(
        &rig.control,
        &Caller::Owner,
        "secrets/reveal",
        json!({"provider": "form", "name": "deploy_token"}),
    );
    assert_eq!(shown["result"]["value"], VALUE);
    let row = &ask(&rig.control, &Caller::Owner, "secrets/list", json!({}))["result"]["secrets"][0];
    assert_eq!(
        (row["kept"].as_str(), row["name"].as_str()),
        (Some("process"), Some("deploy_token"))
    );
}

#[test]
fn a_form_declined_a_link_that_ends_or_a_name_that_is_none_sets_nothing() {
    let rig = rig("set_refused");
    let params = json!({"provider": "form", "name": "deploy_token"});
    let (declined, _) = set_through(&rig, &params, |asked| {
        Some(json!({"jsonrpc": "2.0", "id": asked["id"], "result": {"action": "decline"}}))
    });
    assert_eq!(declined["error"]["code"], REFUSED, "{declined}");
    let (silent, _) = set_through(&rig, &params, |_| None);
    assert_eq!(silent["error"]["code"], REFUSED, "{silent}");
    let (unknown, sent) = set_through(&rig, &json!({"provider": "ghost", "name": "x"}), |_| None);
    assert_eq!(unknown["error"]["code"], NOT_FOUND, "{unknown}");
    assert!(
        sent.is_empty(),
        "nothing was asked for a provider this host has not set up"
    );
    let (nameless, _) = set_through(&rig, &json!({"provider": "form"}), |_| None);
    assert_eq!(nameless["error"]["code"], BAD_PARAMS, "{nameless}");
    assert!(rig.hub.vault().rows().is_empty());
}

#[test]
fn a_set_with_nothing_to_seal_the_answer_with_is_refused_before_anything_is_asked() {
    let rig = rig("no_asker");
    let (client, host) = crate::local::pair(1 << 20, Arc::new(AtomicBool::new(false)));
    let request = json!({"jsonrpc": "2.0", "id": 3, "method": "secrets/set", "params": {"provider": "form", "name": "x"}});
    let ended = rig
        .layers
        .control_asking(&request, None, Duration::from_secs(1), &host, &|_| None);
    let ended: Value = serde_json::from_slice(&ended).expect("JSON");
    assert_eq!(ended["error"]["code"], REFUSED, "{ended}");
    assert!(matches!(
        client.receive(Some(Duration::from_millis(50))),
        Err(_) | Ok(None)
    ));
}

#[test]
fn a_provider_entry_is_set_up_with_plain_settings_and_a_secret_taken_from_another_provider() {
    let (rig, config) = rig_in("configure", true);
    let set = ask(
        &rig.control,
        &Caller::Owner,
        "secrets/configure",
        json!({"name": "work", "provider": "bitwarden", "keep": "close",
            "settings": {"command": "bw", "part": "password"},
            "from": {"session": {"entry": "form", "name": "bw_session"}}}),
    );
    assert_eq!(set["result"]["saved"], true, "{set}");
    let text = std::fs::read_to_string(&config).expect("canoa.cfg");
    assert!(text.contains("[secrets.providers.work]"), "{text}");
    assert!(text.contains("provider = \"bitwarden\""), "{text}");
    assert!(text.contains("name = \"bw_session\""), "{text}");
    let listed = ask(&rig.control, &Caller::Owner, "secrets/providers", json!({}));
    let entries = listed["result"]["entries"].as_array().expect("entries");
    let work = entries
        .iter()
        .find(|entry| entry["name"] == "work")
        .expect("the entry is listed");
    assert_eq!(work["provider"], "bitwarden");
    assert_eq!(work["settings"]["command"], "bw");
    assert_eq!(
        work["from"]["session"],
        json!({"entry": "form", "name": "bw_session"})
    );
}

#[test]
fn machines_that_share_vaults_are_answered_and_whether_each_setup_looks_is_written_to_canoa_cfg() {
    let (rig, config) = rig_in("nearby", true);
    let vault = rig.hub.vault();
    vault.configure(
        crate::secrets::catalog::Catalog::carried_in(None),
        crate::secrets::settings::source_of(files_of(&config)),
    );
    vault.hears(|_| {
        let at = vec!["192.0.2.7:7722".parse().expect("an address")];
        Ok(vec![canoa_guacara::Nearby::new("desk", at)])
    });
    let owner = |method: &str, params: Value| ask(&rig.control, &Caller::Owner, method, params);
    let found = owner("secrets/nearby", json!({"seconds": 1}));
    assert_eq!(
        found["result"]["nearby"],
        json!([{"provider": "guacara-remote", "name": "desk",
            "settings": {"address": "tcp://192.0.2.7:7722"}}]),
        "{found}"
    );
    let looks = |provider: &str| {
        let listed = owner("secrets/providers", json!({}));
        let all = listed["result"]["providers"].as_array().expect("providers");
        let found = all.iter().find(|each| each["id"] == provider);
        found.expect("offered")["nearby"].clone()
    };
    assert_eq!(looks("guacara-remote"), "asked");
    assert_eq!(looks("guacara-file"), Value::Null);
    let written = || std::fs::read_to_string(&config).expect("canoa.cfg");
    owner("secrets/look_nearby", json!({"always": true}));
    assert!(written().contains("look_nearby = true"), "{}", written());
    assert_eq!(looks("guacara-remote"), "always");
    owner("secrets/look_nearby", json!({"always": false}));
    assert!(!written().contains("look_nearby"), "{}", written());
    assert_eq!(looks("guacara-remote"), "asked");
}

#[test]
fn a_secret_is_never_written_to_canoa_cfg_and_only_a_setting_that_may_be_taken_from_a_secret_is() {
    let (rig, config) = rig_in("configure_refused", true);
    let typed = ask(
        &rig.control,
        &Caller::Owner,
        "secrets/configure",
        json!({"name": "work", "provider": "bitwarden",
            "settings": {"session": "typed-key-zq9-made-up"}}),
    );
    let why = typed["error"]["message"].as_str().expect("refused");
    assert!(why.contains("is a secret"), "{why}");
    assert!(
        !why.contains("typed-key-zq9"),
        "the refusal repeats the value"
    );
    let plain = ask(
        &rig.control,
        &Caller::Owner,
        "secrets/configure",
        json!({"name": "work", "provider": "bitwarden",
            "from": {"part": {"entry": "form", "name": "which"}}}),
    );
    assert!(
        plain["error"]["message"]
            .as_str()
            .is_some_and(|why| why.contains("does not take part")),
        "{plain}"
    );
    let ghost = ask(
        &rig.control,
        &Caller::Owner,
        "secrets/configure",
        json!({"name": "work", "provider": "ghost"}),
    );
    assert!(ghost["error"].is_object(), "{ghost}");
    let unknown = ask(
        &rig.control,
        &Caller::Owner,
        "secrets/configure",
        json!({"name": "work", "provider": "bitwarden", "settings": {"surprise": 1}}),
    );
    assert!(unknown["error"].is_object(), "{unknown}");
    let after = std::fs::read_to_string(&config).expect("canoa.cfg");
    assert!(
        !after.contains("secrets") && !after.contains("typed-key"),
        "nothing was written: {after}"
    );
}

#[test]
fn an_entry_is_removed_unless_a_name_or_the_default_still_points_at_it() {
    let (rig, config) = rig_in("configure_remove", true);
    for (name, entry) in [("work", "work"), ("other", "other")] {
        let set = ask(
            &rig.control,
            &Caller::Owner,
            "secrets/configure",
            json!({"name": entry, "provider": "bitwarden"}),
        );
        assert_eq!(set["result"]["saved"], true, "{name}: {set}");
    }
    std::fs::write(
        &config,
        format!(
            "{}\n[secrets.names]\ngithub = \"work\"\n",
            std::fs::read_to_string(&config).expect("canoa.cfg")
        ),
    )
    .expect("a name points at work");
    let kept = ask(
        &rig.control,
        &Caller::Owner,
        "secrets/configure",
        json!({"name": "work", "remove": true}),
    );
    assert!(kept["error"].is_object(), "{kept}");
    let removed = ask(
        &rig.control,
        &Caller::Owner,
        "secrets/configure",
        json!({"name": "other", "remove": true}),
    );
    assert_eq!(removed["result"]["removed"], true, "{removed}");
    let missing = ask(
        &rig.control,
        &Caller::Owner,
        "secrets/configure",
        json!({"name": "other", "remove": true}),
    );
    assert!(missing["error"].is_object(), "{missing}");
}

/// The person's other programs' credentials, in the in-memory store that stands for the operating system's in a test: the real
/// listing code runs over it, and no test reaches the real store.
fn foreign(service: &str, users: &[(&str, &[u8])]) {
    let store = crate::accounts::store::KeyringStore::new(service);
    for (user, bytes) in users {
        store
            .entry(user)
            .expect("an entry")
            .set_secret(bytes)
            .expect("kept");
    }
}

#[test]
fn the_system_vault_lists_what_canoa_holds_and_what_the_stores_other_programs_hold_and_reveals_either()
 {
    let (rig, _config) = rig_in("os_entries", true);
    let tag = format!("outside-{}", std::process::id());
    let own = format!("{tag}.canoa");
    // The in-memory store stands for the operating system's: a vault lists as another program's what is under its service and `.others`.
    let service = format!("{own}.others");
    foreign(
        &service,
        &[
            ("alice", b"hunter2"),
            ("bob", b"second"),
            ("device", &[0xff, 0x00, 0xfe, 0x80, 0x01]),
        ],
    );
    let set = ask(
        &rig.control,
        &Caller::Owner,
        "secrets/configure",
        json!({"name": "os", "provider": "system", "settings": {"service": own}}),
    );
    assert_eq!(set["result"]["saved"], true, "{set}");
    rig.hub.vault().put_in("os", "deploy", VALUE).expect("kept");
    rig.hub.vault().put_in("os", "token", "t0k").expect("kept");

    let listed = ask(&rig.control, &Caller::Owner, "secrets/list", json!({}));
    let rows: Vec<&Value> = listed["result"]["secrets"]
        .as_array()
        .expect("secrets")
        .iter()
        .filter(|row| {
            row["provider"] == "os"
                && row["name"].as_str().is_some_and(|name| {
                    name == "deploy" || name == "token" || name.starts_with(&service)
                })
        })
        .collect();
    let by_name: Vec<(&str, bool)> = rows
        .iter()
        .map(|row| {
            (
                row["name"].as_str().unwrap(),
                row["foreign"].as_bool().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        by_name,
        [
            ("deploy", false),
            (format!("{service}/alice").as_str(), true),
            (format!("{service}/bob").as_str(), true),
            (format!("{service}/device").as_str(), true),
            ("token", false),
        ],
        "five entries, three of them another program's"
    );
    assert!(
        !listed.to_string().contains("hunter2"),
        "a list holds no value"
    );

    let alice = ask(
        &rig.control,
        &Caller::Owner,
        "secrets/reveal",
        json!({"provider": "os", "name": format!("{service}/alice")}),
    );
    assert_eq!(alice["result"]["value"], "hunter2", "{alice}");
    let binary = ask(
        &rig.control,
        &Caller::Owner,
        "secrets/reveal",
        json!({"provider": "os", "name": format!("{service}/device")}),
    );
    assert!(
        binary["error"]["message"]
            .as_str()
            .is_some_and(|why| why.contains("not text")),
        "{binary}"
    );

    // A key with no grant reaches none of it.
    let denied = peer(&[Grant::ConfigRead]);
    for method in ["secrets/list", "secrets/reveal"] {
        let answer = ask(
            &rig.control,
            &denied,
            method,
            json!({"provider": "os", "name": format!("{service}/alice")}),
        );
        assert_eq!(answer["error"]["code"], DENIED, "{method}: {answer}");
        assert!(!answer.to_string().contains("hunter2"));
    }
    // An agent's request for the same name is answered by no vault unless the person routed names to this one.
    assert!(
        rig.hub
            .vault()
            .recall("s1", &format!("{service}/alice"))
            .is_none()
    );

    let gone = ask(
        &rig.control,
        &Caller::Owner,
        "secrets/forget",
        json!({"provider": "os", "name": format!("{service}/bob")}),
    );
    assert_eq!(gone["result"]["forgot"], true, "{gone}");
    let again = ask(
        &rig.control,
        &Caller::Owner,
        "secrets/reveal",
        json!({"provider": "os", "name": format!("{service}/bob")}),
    );
    assert_eq!(again["error"]["code"], NOT_FOUND, "{again}");
    for name in ["deploy", "token"] {
        rig.hub.vault().forget_in("os", name).expect("forgotten");
    }
    let store = crate::accounts::store::KeyringStore::new(service);
    for user in ["alice", "device"] {
        store
            .entry(user)
            .expect("an entry")
            .delete_credential()
            .expect("removed");
    }
}

#[test]
fn the_operating_systems_store_is_not_offered_where_it_does_not_answer() {
    let _no_store = crate::accounts::store::naming_os_store(Err(
        "the operating system's credential store is not available (no session bus)".to_owned(),
    ));
    let rig = rig("no-store");
    let providers = ask(&rig.control, &Caller::Owner, "secrets/providers", json!({}));
    let result = &providers["result"];
    let ids: Vec<&str> = result["providers"]
        .as_array()
        .expect("providers")
        .iter()
        .filter_map(|provider| provider["id"].as_str())
        .collect();
    assert_eq!(ids, ["file", "form"], "{providers}");
    let names: Vec<&str> = result["entries"]
        .as_array()
        .expect("entries")
        .iter()
        .filter_map(|entry| entry["name"].as_str())
        .collect();
    assert_eq!(names, ["file", "form"], "{providers}");
    assert_eq!(result["system_store"]["available"], false);
    let file = result["providers"]
        .as_array()
        .and_then(|all| all.iter().find(|provider| provider["id"] == "file"))
        .expect("the sealed files");
    let said = file["description"].as_str().expect("a description");
    assert!(
        said.contains("`auto` keeps accounts") && said.contains("no session bus"),
        "{said}"
    );
    let listed = ask(&rig.control, &Caller::Owner, "secrets/list", json!({}));
    assert_eq!(listed["result"]["unread"], json!([]), "{listed}");
}

// A provider entry that can be locked, and `secrets/unlock`.

use crate::secrets::safe;

/// A made-up password no real one looks like, so a leak is found by its text.
const PASSWORD: &str = "kx4-not-a-real-password-91cd";

/// A rig whose vault offers the stand-in safe, with `entries` as the text of `[secrets.providers]` in its canoa.cfg.
fn rig_with_safe(name: &str, entries: &str) -> Rig {
    let (rig, config) = rig_in(name, true);
    std::fs::write(&config, entries).expect("a canoa.cfg");
    let mut registry = coqui_acp_api::guatiao::library::Registry::new("canoa", "0.0.0");
    safe::register(&mut registry);
    rig.hub.vault().configure(
        crate::secrets::catalog::Catalog::from_registries(vec![("test".to_owned(), registry)]),
        crate::secrets::settings::source_of(files_of(&config)),
    );
    rig
}

fn safe_entry(tag: &str, extra: &str) -> String {
    format!(
        "[secrets.providers.safe]\nprovider = \"safe\"\ntag = \"{tag}\"\npassword = \"{PASSWORD}\"\n{extra}\n"
    )
}

/// Runs `secrets/unlock` on a link of its own, and answers its form with `answer`; the line the host ends with, and every line it sent.
fn unlock_through(
    rig: &Rig,
    provider: &str,
    answer: impl FnOnce(&Value) -> Option<Value>,
) -> (Value, Vec<String>) {
    let (client, host) = crate::local::pair(1 << 20, Arc::new(AtomicBool::new(false)));
    let request = json!({"jsonrpc": "2.0", "id": 9, "method": "secrets/unlock", "params": {"provider": provider}});
    let asker = rig.hub.asker_of(None);
    let mut sent = Vec::new();
    let ended = std::thread::scope(|scope| {
        let worker = scope.spawn(|| {
            rig.layers.control_asking(
                &request,
                asker.as_ref(),
                Duration::from_secs(20),
                &host,
                &|_| None,
            )
        });
        // A form is put only when the host holds nothing that unlocks the entry: wait a moment for one.
        if let Ok(Some(line)) = client.receive(Some(Duration::from_millis(1500))) {
            sent.push(String::from_utf8_lossy(&line).into_owned());
            let asked: Value = serde_json::from_slice(&line).expect("JSON");
            match answer(&asked) {
                Some(reply) => client.send(reply.to_string().as_bytes()).expect("sent"),
                None => client.close(),
            }
        }
        worker.join().expect("the call ended")
    });
    (serde_json::from_slice(&ended).expect("JSON"), sent)
}

fn safe_lock(rig: &Rig) -> Value {
    let listed = ask(&rig.control, &Caller::Owner, "secrets/providers", json!({}));
    listed["result"]["entries"]
        .as_array()
        .and_then(|entries| entries.iter().find(|entry| entry["name"] == "safe"))
        .map(|entry| entry["lock"].clone())
        .expect("the safe is listed")
}

#[test]
fn a_provider_that_locks_is_listed_with_its_state_and_one_that_cannot_has_none() {
    let rig = rig_with_safe("lock_listed", &safe_entry("ctl_listed", ""));
    let listed = ask(&rig.control, &Caller::Owner, "secrets/providers", json!({}));
    let result = &listed["result"];
    let provider = |id: &str| {
        result["providers"]
            .as_array()
            .and_then(|all| all.iter().find(|each| each["id"] == id))
            .expect("a provider")
            .clone()
    };
    assert_eq!(provider("safe")["can_lock"], true, "{listed}");
    assert_eq!(provider("form")["can_lock"], false);
    let lock = safe_lock(&rig);
    assert_eq!(lock["state"], "locked", "{lock}");
    assert_eq!(lock["takes_secret"], true);
    assert_eq!(lock["unlock_with"], Value::Null);
    let form = result["entries"]
        .as_array()
        .and_then(|all| all.iter().find(|each| each["name"] == "form"))
        .expect("the form entry");
    assert_eq!(form["lock"], Value::Null, "{form}");
    // What the listing says of the lock holds no password (the stand-in is configured with its own as a plain setting).
    assert!(!lock.to_string().contains(PASSWORD), "{lock}");
}

#[test]
fn unlocking_by_asking_keeps_the_password_as_chosen_and_asks_again_only_when_it_was_not_kept() {
    let rig = rig_with_safe("lock_prompt", &safe_entry("ctl_prompt", ""));
    let (ended, sent) = unlock_through(&rig, "safe", |asked| {
        assert_eq!(asked["method"], "_coqui_acp/secret_request");
        let schema = asked["params"]["schema"].as_str().expect("a schema");
        assert!(
            schema.contains("\"secret\"")
                && schema.contains("Until Canoa closes")
                && !schema.contains("Remember"),
            "{schema}"
        );
        assert!(
            asked["params"]["message"]
                .as_str()
                .is_some_and(|text| text.contains("safe")),
            "{asked}"
        );
        Some(app_answers_field(
            &rig.hub,
            asked,
            r#"{"keep":"close"}"#,
            "secret",
            Some(PASSWORD),
        ))
    });
    assert_eq!(ended["result"], json!({"unlocked": true}), "{ended}");
    assert_eq!(ended["id"], 9);
    assert!(!sent.join("\n").contains(PASSWORD) && !ended.to_string().contains(PASSWORD));
    assert_eq!(safe_lock(&rig)["state"], "unlocked");
    // It locks again, and what was kept opens it without a question.
    safe::shut("ctl_prompt");
    let (again, asked_again) = unlock_through(&rig, "safe", |asked| panic!("asked again: {asked}"));
    assert_eq!(again["result"], json!({"unlocked": true}), "{again}");
    assert!(asked_again.is_empty());
    assert_eq!(safe::given("ctl_prompt").len(), 2);

    // Kept "once", a password is asked for the next time.
    let once = rig_with_safe("lock_once", &safe_entry("ctl_once", ""));
    let (done, _) = unlock_through(&once, "safe", |asked| {
        Some(app_answers_field(
            &once.hub,
            asked,
            r#"{"keep":"once"}"#,
            "secret",
            Some(PASSWORD),
        ))
    });
    assert_eq!(done["result"], json!({"unlocked": true}), "{done}");
    safe::shut("ctl_once");
    let (second, questions) = unlock_through(&once, "safe", |_| None);
    assert_eq!(second["error"]["code"], REFUSED, "{second}");
    assert_eq!(questions.len(), 1, "it was asked for the password again");
}

#[test]
fn a_wrong_password_is_refused_with_the_providers_words_and_leaves_it_locked_and_unkept() {
    let rig = rig_with_safe("lock_wrong", &safe_entry("ctl_wrong", ""));
    let (ended, sent) = unlock_through(&rig, "safe", |asked| {
        Some(app_answers_field(
            &rig.hub,
            asked,
            r#"{"keep":"close"}"#,
            "secret",
            Some("not-the-one-9"),
        ))
    });
    assert_eq!(ended["error"]["code"], REFUSED, "{ended}");
    let message = ended["error"]["message"].as_str().expect("a message");
    assert!(message.contains("not the safe's password"), "{message}");
    assert!(!message.contains("not-the-one-9") && !sent.join("\n").contains("not-the-one-9"));
    assert_eq!(safe_lock(&rig)["state"], "locked");
    // The wrong one was not kept: the next unlock asks.
    let (_, questions) = unlock_through(&rig, "safe", |_| None);
    assert_eq!(questions.len(), 1);
    assert_eq!(safe::given("ctl_wrong"), [Some("not-the-one-9".to_owned())]);
}

#[test]
fn another_entry_that_holds_the_password_unlocks_it_with_no_question() {
    let keys =
        std::env::temp_dir().join(format!("canoa-secrets-control-keys-{}", std::process::id()));
    let entries = format!(
        "{}\n[secrets.providers.keys]\nprovider = \"file\"\ndirectory = {:?}\n",
        safe_entry("ctl_from", "unlock_with = \"keys:keyring-password\""),
        keys.to_string_lossy()
    );
    let rig = rig_with_safe("lock_from", &entries);
    rig.hub
        .vault()
        .set("keys", "keyring-password", PASSWORD.as_bytes(), "session")
        .expect("the password is kept in the other entry");
    assert_eq!(safe_lock(&rig)["unlock_with"], "keys:keyring-password");
    let (ended, sent) = unlock_through(&rig, "safe", |asked| panic!("asked: {asked}"));
    assert_eq!(ended["result"], json!({"unlocked": true}), "{ended}");
    assert!(sent.is_empty());
    assert_eq!(safe::given("ctl_from"), [Some(PASSWORD.to_owned())]);
    let _ = std::fs::remove_dir_all(&keys);
}

#[test]
fn a_store_that_asks_for_its_password_itself_is_opened_by_its_own_prompt_and_not_asked_here() {
    let rig = rig_with_safe(
        "lock_itself",
        &safe_entry("ctl_itself", "asks_itself = true"),
    );
    assert_eq!(safe_lock(&rig)["takes_secret"], false);
    let (ended, sent) = unlock_through(&rig, "safe", |asked| panic!("asked: {asked}"));
    assert_eq!(ended["result"], json!({"unlocked": true}), "{ended}");
    assert!(sent.is_empty());
    assert_eq!(safe::given("ctl_itself"), [None]);
}

#[test]
fn an_entry_that_cannot_be_locked_or_is_not_there_is_refused_and_nothing_is_asked() {
    let rig = rig_with_safe("lock_refused", &safe_entry("ctl_refused", ""));
    let (form, sent) = unlock_through(&rig, "form", |asked| panic!("asked: {asked}"));
    assert_eq!(form["error"]["code"], REFUSED, "{form}");
    let (ghost, _) = unlock_through(&rig, "ghost", |_| None);
    assert_eq!(ghost["error"]["code"], NOT_FOUND, "{ghost}");
    assert!(sent.is_empty());
    let (nameless, _) = {
        let (client, host) = crate::local::pair(1 << 20, Arc::new(AtomicBool::new(false)));
        let request = json!({"jsonrpc": "2.0", "id": 1, "method": "secrets/unlock", "params": {}});
        let ended =
            rig.layers
                .control_asking(&request, None, Duration::from_secs(1), &host, &|_| None);
        drop(client);
        (serde_json::from_slice::<Value>(&ended).expect("JSON"), ())
    };
    assert_eq!(nameless["error"]["code"], BAD_PARAMS, "{nameless}");
}

#[test]
fn an_unlock_with_nothing_to_seal_the_answer_with_is_refused_before_anything_is_asked() {
    let rig = rig_with_safe("lock_no_asker", &safe_entry("ctl_no_asker", ""));
    let (_client, host) = crate::local::pair(1 << 20, Arc::new(AtomicBool::new(false)));
    let request = json!({"jsonrpc": "2.0", "id": 3, "method": "secrets/unlock", "params": {"provider": "safe"}});
    let ended = rig
        .layers
        .control_asking(&request, None, Duration::from_secs(1), &host, &|_| None);
    let ended: Value = serde_json::from_slice(&ended).expect("JSON");
    assert_eq!(ended["error"]["code"], REFUSED, "{ended}");
}

#[test]
fn secrets_unlock_needs_the_secrets_grant_and_a_link() {
    let rig = rig("unlock_grant");
    let answer = ask(
        &rig.control,
        &peer(&[Grant::ConfigRead]),
        "secrets/unlock",
        json!({"provider": "form"}),
    );
    assert_eq!(answer["error"]["code"], DENIED, "{answer}");
    let owner = ask(
        &rig.control,
        &Caller::Owner,
        "secrets/unlock",
        json!({"provider": "form"}),
    );
    assert_eq!(owner["error"]["code"], REFUSED, "{owner}");
}

#[test]
fn an_entry_is_set_up_with_the_secret_that_unlocks_it_and_a_setup_that_cannot_work_is_refused() {
    let rig = rig_with_safe("configure_unlock", "");
    let keys = std::env::temp_dir().join(format!(
        "canoa-secrets-configure-keys-{}",
        std::process::id()
    ));
    let configure = |params: Value| ask(&rig.control, &Caller::Owner, "secrets/configure", params);
    let saved = configure(
        json!({"name": "keys", "provider": "file", "settings": {"directory": keys.to_string_lossy()}}),
    );
    assert_eq!(saved["result"]["saved"], true, "{saved}");
    let saved = configure(json!({
        "name": "safe", "provider": "safe", "settings": {"tag": "ctl_configure"},
        "unlock_with": "keys:keyring-password",
    }));
    assert_eq!(saved["result"]["saved"], true, "{saved}");
    assert_eq!(safe_lock(&rig)["unlock_with"], "keys:keyring-password");
    for (params, why) in [
        (
            json!({"name": "other", "provider": "safe", "unlock_with": "form:x"}),
            "asks you each time",
        ),
        (
            json!({"name": "other", "provider": "file", "unlock_with": "keys:x"}),
            "cannot be locked",
        ),
        (
            json!({"name": "other", "provider": "safe", "unlock_with": "ghost:x"}),
            "no provider",
        ),
        (
            json!({"name": "other", "provider": "safe", "unlock_with": "nocolon"}),
            "entry:name",
        ),
    ] {
        let refused = configure(params);
        assert_eq!(refused["error"]["code"], REFUSED, "{refused}");
        let message = refused["error"]["message"].as_str().expect("a message");
        assert!(message.contains(why), "{message}");
    }
    // Nothing refused was written.
    let listed = ask(&rig.control, &Caller::Owner, "secrets/providers", json!({}));
    assert!(
        !listed["result"]["entries"]
            .as_array()
            .expect("entries")
            .iter()
            .any(|entry| entry["name"] == "other"),
        "{listed}"
    );
    let _ = std::fs::remove_dir_all(&keys);
}

#[test]
fn the_knowledge_layers_namespace_does_not_take_the_hosts_own_kb_methods() {
    let rig = rig("kbspace");
    // `kb/offers` and `kb/test` are the host's, which lists and tries the backends of Settings: with no accounts to ask it refuses,
    // and the knowledge layer, which has the namespace `kb` and answers no method, is not asked.
    for method in ["kb/offers", "kb/test"] {
        let answer = ask(&rig.control, &Caller::Owner, method, json!({}));
        assert_eq!(answer["error"]["code"], REFUSED, "{method}: {answer}");
        let message = answer["error"]["message"].as_str().expect("a message");
        assert!(!message.contains("answers no method"), "{message}");
    }
    // Any other method of the namespace is the layer's, which has none.
    let other = ask(&rig.control, &Caller::Owner, "kb/search", json!({}));
    assert_eq!(other["error"]["code"], NO_METHOD, "{other}");
}

#[test]
fn a_call_that_names_a_language_is_answered_in_it_and_one_nobody_wrote_stays_english() {
    let rig = rig("language");
    let ask_in = |language: &str, method: &str, params: Value| {
        let mut params = params;
        params["language"] = json!(language);
        ask(&rig.control, &Caller::Owner, method, params)
    };
    let labels = |answer: &Value| -> Vec<String> {
        answer["result"]["keeps"]
            .as_array()
            .expect("keeps")
            .iter()
            .filter_map(|keep| keep["label"].as_str().map(str::to_owned))
            .collect()
    };
    let english = ask_in("en", "secrets/list", json!({}));
    let spanish = ask_in("es-PR", "secrets/list", json!({}));
    let unknown = ask_in("xx", "secrets/list", json!({}));
    assert!(
        labels(&english).contains(&"This session".to_owned()),
        "{english}"
    );
    assert!(
        labels(&spanish).contains(&"Esta sesión".to_owned()),
        "{spanish}"
    );
    assert_eq!(unknown, english, "a language nobody wrote is English");
    // The ids a client reads are never words.
    assert_eq!(
        spanish["result"]["keeps"][0]["id"],
        english["result"]["keeps"][0]["id"]
    );
    // A provider says what it is in the person's language.
    let providers = ask_in("es", "secrets/providers", json!({}));
    let titles: Vec<&str> = providers["result"]["providers"]
        .as_array()
        .expect("providers")
        .iter()
        .filter_map(|each| each["title"].as_str())
        .collect();
    assert!(
        !ask_in("en", "secrets/providers", json!({}))["result"]["providers"]
            .to_string()
            .contains("Formulario"),
        "English stays English"
    );
    assert!(titles.contains(&"Formulario"), "{titles:?}");
    // A refusal is worded too, with the values it names kept.
    let refused = ask_in(
        "es",
        "secrets/reveal",
        json!({"provider": "nothing", "name": "x"}),
    );
    assert_eq!(
        refused["error"]["message"], "nothing no guarda ningún secreto llamado x",
        "{refused}"
    );
    let plain = ask(
        &rig.control,
        &Caller::Owner,
        "secrets/reveal",
        json!({"provider": "nothing", "name": "x"}),
    );
    assert_eq!(
        plain["error"]["message"],
        "nothing holds no secret called x"
    );
    let missing = ask_in("es", "secrets/reveal", json!({"provider": "form"}));
    assert_eq!(
        missing["error"]["message"], "name debe ser un texto",
        "{missing}"
    );
    let unlock = ask_in("es", "secrets/unlock", json!({"provider": "nothing"}));
    assert_eq!(
        unlock["error"]["message"], "nothing no es una entrada de proveedor que se pueda bloquear",
        "{unlock}"
    );
}
