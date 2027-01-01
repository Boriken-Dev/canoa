//! `portal/*` over a Docker controller the stand-in engine plays: what the people's hosts are, ending and removing one, the settings
//! that name the controller, and a key without the grant turned away from every method.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "tests name what they use from std"
)]

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use canoa::instance_controller::{LinkSecret, Person, Rights, Start};
use canoa_containers::standin::Standin;
use serde_json::{Value, json};

use super::*;
use crate::portal::Settings;
use crate::portal::admin::Files;

const IMAGE: &str = "registry.example/canoa@sha256:0123";
const KEY: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

fn ask(control: &Control, caller: &Caller, method: &str, params: Value) -> Value {
    let line =
        serde_json::to_vec(&json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params}))
            .expect("encodes");
    let answer = control.handle(caller, &line).expect("answered");
    serde_json::from_slice(&answer).expect("JSON")
}

fn admin() -> Caller {
    Caller::Peer {
        id: "sha256:admin".to_owned(),
        grants: [Grant::Portal].into_iter().collect(),
        own: false,
    }
}

fn scratch() -> PathBuf {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let dir = crate::test_isolation::temp_dir().join(format!(
        "canoa-portal-admin-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::SeqCst)
    ));
    std::fs::create_dir_all(&dir).expect("made");
    dir
}

fn engine() -> Standin {
    let engine = Standin::docker().with_option("name=userns");
    engine.add_image(IMAGE);
    engine
}

/// A system canoa.cfg whose portal runs its people in containers of `engine`.
fn portal_file(dir: &Path, engine: &Standin) -> PathBuf {
    let file = dir.join("canoa.cfg");
    std::fs::write(
        &file,
        format!(
            "[portal.instances]\ncontroller = \"docker\"\n[portal.instances.settings]\naddress = \"{}\"\nimage = \"{IMAGE}\"\nnetwork = \"canoa\"\ntimeout_seconds = 5\n",
            engine.url()
        ),
    )
    .expect("written");
    file
}

fn control_for(file: &Path) -> Control {
    Control::open(
        None,
        DEFAULT_MAX_RECORDS,
        DEFAULT_MAX_RECORD_BYTES,
        Vec::new(),
    )
    .expect("opens")
    .with_portal_files(Files::at(vec![file.to_owned()], file.to_owned()))
}

/// The portal's own controller, as the portal builds it from `file`, which starts the instance of `name` in `slot`.
fn start(file: &Path, name: &str, slot: u32) {
    let files = Files::at(vec![file.to_owned()], file.to_owned());
    let settings = Settings::from_value(&guatiao::Value::from(files.table().expect("table")))
        .expect("settings");
    let controller = crate::portal::build_controller(&settings).expect("controller");
    let mut start = Start::new(Person::new(format!("uid:{}", 1000 + slot), name, slot));
    start.person.rights = Rights::RootAlias;
    start.secret = Some(LinkSecret::new(KEY));
    start.idle_seconds = 600;
    controller
        .start(start, &canoa::reach::NoReach)
        .expect("a start");
}

fn row<'a>(answer: &'a Value, name: &str) -> &'a Value {
    answer["result"]["instances"]
        .as_array()
        .expect("instances")
        .iter()
        .find(|each| each["name"] == name)
        .expect(name)
}

#[test]
fn a_key_without_the_portal_grant_is_turned_away_from_every_method() {
    let dir = scratch();
    let engine = engine();
    let control = control_for(&portal_file(&dir, &engine));
    start(&dir.join("canoa.cfg"), "ana", 7);
    let others: Vec<Grant> = Grant::all().to_vec();
    let all_but = Caller::Peer {
        id: "sha256:all".to_owned(),
        grants: others.into_iter().collect(),
        own: false,
    };
    let none = Caller::Peer {
        id: "sha256:none".to_owned(),
        grants: Default::default(),
        own: false,
    };
    for caller in [&all_but, &none] {
        for method in [
            "portal/instances",
            "portal/stop",
            "portal/remove",
            "portal/settings",
            "portal/settings_set",
        ] {
            let answer = ask(&control, caller, method, json!({"name": "ana"}));
            assert_eq!(answer["error"]["code"], DENIED, "{method}: {answer}");
            assert!(
                answer["error"]["message"]
                    .as_str()
                    .is_some_and(|words| words.contains("portal")),
                "{method}: the refusal names the grant: {answer}"
            );
        }
    }
    assert!(
        engine.running("canoa-p7"),
        "a refused stop ended nothing: {:?}",
        engine.containers()
    );
    // The person's own browser holds every grant a portal's host gives and never this one.
    assert!(!Grant::all().contains(&Grant::Portal));
    let owner = ask(&control, &Caller::Owner, "portal/instances", json!({}));
    assert!(owner["result"]["instances"].is_array(), "{owner}");
    std::fs::remove_dir_all(&dir).expect("cleanup");
}

#[test]
fn the_instances_listed_are_the_controllers_with_their_state_storage_and_limits() {
    let dir = scratch();
    let engine = engine();
    let file = portal_file(&dir, &engine);
    let control = control_for(&file);
    start(&file, "ana", 7);
    start(&file, "bob", 8);
    let settings = Settings::from_value(&guatiao::Value::from(
        Files::at(vec![file.clone()], file.clone())
            .table()
            .expect("table"),
    ))
    .expect("settings");
    crate::portal::build_controller(&settings)
        .expect("controller")
        .stop(
            canoa::instance_controller::Stop::of("uid:1008", "bob", 8),
            &canoa::reach::NoReach,
        )
        .expect("a stop");

    let answer = ask(&control, &admin(), "portal/instances", json!({}));
    let result = &answer["result"];
    assert_eq!(result["configured"], true, "{answer}");
    assert_eq!(result["controller"]["id"], "docker");
    assert!(
        result["controller"]["storage"]
            .as_array()
            .expect("storage")
            .contains(&json!("persistent"))
    );
    assert_eq!(result["limits"]["cpu_millis"], 2000);
    assert_eq!(result["limits"]["pids"], 512);
    let ana = row(&answer, "ana");
    assert_eq!(
        (ana["state"].as_str(), ana["slot"].as_u64(), &ana["person"]),
        (Some("running"), Some(7), &json!("uid:1007"))
    );
    assert_eq!(ana["storage"], true);
    let bob = row(&answer, "bob");
    assert_eq!(bob["state"], "absent");
    assert_eq!(bob["storage"], true, "the home is kept when the host ends");
    assert!(bob["busy"].is_null());
    std::fs::remove_dir_all(&dir).expect("cleanup");
}

#[test]
fn a_portal_that_is_not_set_up_lists_nothing_and_a_controller_it_cannot_build_is_said() {
    let dir = scratch();
    let file = dir.join("canoa.cfg");
    std::fs::write(&file, "[host]\n").expect("written");
    let control = control_for(&file);
    let answer = ask(&control, &admin(), "portal/instances", json!({}));
    assert_eq!(answer["result"]["configured"], false, "{answer}");
    assert_eq!(answer["result"]["instances"], json!([]));

    std::fs::write(&file, "[portal.instances]\ncontroller = \"nonesuch\"\n").expect("written");
    let answer = ask(&control, &admin(), "portal/instances", json!({}));
    assert_eq!(answer["result"]["configured"], true);
    assert!(
        answer["result"]["problem"]
            .as_str()
            .is_some_and(|why| why.contains("nonesuch")),
        "{answer}"
    );
    std::fs::remove_dir_all(&dir).expect("cleanup");
}

#[test]
fn stop_ends_one_instance_and_leaves_the_files_and_remove_deletes_them_too() {
    let dir = scratch();
    let engine = engine();
    let file = portal_file(&dir, &engine);
    let control = control_for(&file);
    start(&file, "ana", 7);
    start(&file, "bob", 8);

    let stopped = ask(&control, &admin(), "portal/stop", json!({"name": "ana"}));
    assert_eq!(stopped["result"]["stopped"], "ana", "{stopped}");
    assert!(!engine.running("canoa-p7") && engine.running("canoa-p8"));
    assert_eq!(engine.volumes().len(), 2, "stopping keeps every home");

    // A running instance is ended first: the volume cannot go while it runs.
    let removed = ask(&control, &admin(), "portal/remove", json!({"name": "bob"}));
    assert_eq!(removed["result"]["removed"], "bob", "{removed}");
    assert_eq!(removed["result"]["storage"], true);
    assert!(!engine.running("canoa-p8"));
    assert_eq!(engine.volumes().len(), 1);
    let removed = ask(&control, &admin(), "portal/remove", json!({"name": "ana"}));
    assert_eq!(removed["result"]["storage"], true, "{removed}");
    assert!(engine.volumes().is_empty() && engine.containers().is_empty());

    let nobody = ask(&control, &admin(), "portal/stop", json!({"name": "ana"}));
    assert_eq!(nobody["error"]["code"], NOT_FOUND, "{nobody}");
    let missing = ask(&control, &admin(), "portal/stop", json!({}));
    assert_eq!(missing["error"]["code"], BAD_PARAMS, "{missing}");
    std::fs::remove_dir_all(&dir).expect("cleanup");
}

#[test]
fn the_settings_read_are_the_files_typed_with_each_controllers_form() {
    let dir = scratch();
    let engine = engine();
    let file = portal_file(&dir, &engine);
    let control = control_for(&file);
    let answer = ask(&control, &admin(), "portal/settings", json!({}));
    let result = &answer["result"];
    assert_eq!(result["configured"], true, "{answer}");
    assert_eq!(result["instances"]["values"]["controller"], "docker");
    assert_eq!(result["settings"]["image"], IMAGE);
    assert_eq!(result["settings"]["network"], "canoa");
    let ids: Vec<&str> = result["controllers"]
        .as_array()
        .expect("controllers")
        .iter()
        .filter_map(|each| each["id"].as_str())
        .collect();
    assert!(
        ids.contains(&"system") && ids.contains(&"docker"),
        "{ids:?}"
    );
    let docker = result["controllers"]
        .as_array()
        .expect("controllers")
        .iter()
        .find(|each| each["id"] == "docker")
        .expect("docker");
    assert!(
        docker["schema"]["properties"]["image"].is_object(),
        "its settings are drawn from its own schema: {docker}"
    );
    let members = &result["instances"]["schema"]["properties"];
    assert!(members["controller"].is_object() && members["cpu_millis"].is_object());
    assert!(result["portal"]["schema"]["properties"]["idle_seconds"].is_object());
    assert_eq!(
        result["file"].as_str(),
        file.to_str(),
        "the file a change goes to is named"
    );
    std::fs::remove_dir_all(&dir).expect("cleanup");
}

#[test]
fn settings_are_written_to_the_portals_file_after_the_portal_would_take_them() {
    let dir = scratch();
    let engine = engine();
    let file = portal_file(&dir, &engine);
    let control = control_for(&file);
    let settings = json!({
        "address": engine.url(), "image": IMAGE, "network": "canoa", "timeout_seconds": 5,
        "pull": "never",
    });
    let saved = ask(
        &control,
        &admin(),
        "portal/settings_set",
        json!({
            "portal": {"idle_seconds": 600, "max_hosts": 20},
            "instances": {"controller": "docker", "storage": "instance", "cpu_millis": 3000, "rights": "sudo"},
            "settings": settings,
        }),
    );
    assert_eq!(saved["result"]["saved"], true, "{saved}");
    assert_eq!(saved["result"]["restart"], true);
    let written = std::fs::read_to_string(&file).expect("read");
    let table: toml::Table = toml::from_str(&written).expect("a table");
    let portal = table["portal"].as_table().expect("portal");
    assert_eq!(portal["idle_seconds"].as_integer(), Some(600));
    assert_eq!(portal["max_hosts"].as_integer(), Some(20));
    let instances = portal["instances"].as_table().expect("instances");
    assert_eq!(instances["storage"].as_str(), Some("instance"));
    assert_eq!(instances["rights"].as_str(), Some("sudo"));
    assert_eq!(instances["cpu_millis"].as_integer(), Some(3000));
    assert_eq!(
        instances["settings"]["pull"].as_str(),
        Some("never"),
        "the controller's own table is replaced whole"
    );

    // What the form leaves out is taken out of the file, so the default applies again.
    let again = ask(
        &control,
        &admin(),
        "portal/settings_set",
        json!({"portal": {}, "instances": {"controller": "docker"}, "settings": settings}),
    );
    assert_eq!(again["result"]["saved"], true, "{again}");
    let table: toml::Table =
        toml::from_str(&std::fs::read_to_string(&file).expect("read")).expect("a table");
    let portal = table["portal"].as_table().expect("portal");
    assert!(!portal.contains_key("idle_seconds") && !portal.contains_key("max_hosts"));
    assert!(
        !portal["instances"]
            .as_table()
            .expect("instances")
            .contains_key("cpu_millis")
    );
    std::fs::remove_dir_all(&dir).expect("cleanup");
}

#[test]
fn settings_the_portal_would_refuse_are_not_written() {
    let dir = scratch();
    let engine = engine();
    let file = portal_file(&dir, &engine);
    let control = control_for(&file);
    let before = std::fs::read_to_string(&file).expect("read");
    for params in [
        // A pull nobody knows: the controller refuses its settings.
        json!({"settings": {"image": IMAGE, "pull": "sometimes", "address": engine.url()}}),
        // A controller nothing provides.
        json!({"instances": {"controller": "nonesuch"}, "settings": {}}),
        // A number no setting takes.
        json!({"portal": {"idle_seconds": -5}}),
        // A key the form does not have.
        json!({"instances": {"controller": "docker", "identity": {}}}),
    ] {
        let answer = ask(&control, &admin(), "portal/settings_set", params.clone());
        assert!(answer["error"].is_object(), "{params}: {answer}");
        assert_eq!(
            std::fs::read_to_string(&file).expect("read"),
            before,
            "{params}: the file is as it was"
        );
    }
    std::fs::remove_dir_all(&dir).expect("cleanup");
}
