//! The `docker` controller against a stand-in engine on loopback: what it asks an engine for, in what order, what it cleans up when a
//! start fails, and what it refuses an engine that cannot keep a person's root from being the machine's.
#![cfg(feature = "standin")]
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "tests name what they use from std"
)]

use canoa::instance_controller::{
    Activity, IdMap, InstanceController as _, Link, Person, RemoveStorage, Rights, Start, State,
    StatusOf, Stop, Storage,
};
use canoa_containers::standin::Standin;
use canoa_containers::{Docker, DockerSettings};
use coqui_acp_api::guatiao::Status as Code;
use serde_json::json;

const IMAGE: &str = "registry.example/canoa@sha256:0123";
const KEY: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

fn controller(engine: &Standin, change: impl FnOnce(&mut DockerSettings)) -> Docker {
    let mut settings = DockerSettings::new(IMAGE);
    settings.address = Some(engine.url());
    settings.network = String::from("canoa");
    settings.timeout_seconds = 5;
    change(&mut settings);
    Docker::from(settings)
}

fn start_of(slot: u32, rights: Rights) -> Start {
    let mut person = Person::new(format!("uid:{}", 1000 + slot), "ana", slot);
    person.rights = rights;
    let mut start = Start::new(person);
    start.secret = Some(canoa::instance_controller::LinkSecret::new(KEY));
    start.idle_seconds = 600;
    start
}

fn remapped() -> Standin {
    let engine = Standin::docker().with_option("name=userns");
    engine.add_image(IMAGE);
    engine
}

fn code(error: &coqui_acp_api::guatiao::library::ProviderError) -> Code {
    error.status
}

#[test]
fn the_contract_every_controller_keeps_holds_for_a_docker_with_a_user_namespace() {
    let engine = remapped();
    let docker = controller(&engine, |_| {});
    canoa::instance_controller::contract::check(&docker, 5, 1005);
}

#[test]
fn a_start_asks_the_engine_in_order_and_what_it_makes_is_hardened() {
    let engine = remapped();
    let docker = controller(&engine, |settings| {
        settings.parent = Some(String::from("canoa.slice"));
    });
    let mut start = start_of(7, Rights::RootAlias);
    start.limits.cpu_millis = Some(2000);
    start.limits.memory_bytes = Some(2 << 30);
    start.limits.pids = Some(512);
    let started = docker
        .start(start, &canoa::reach::NoReach)
        .expect("a start");
    assert_eq!(
        started.link,
        Link::Tcp {
            address: String::from("canoa-p7"),
            port: 7870
        }
    );
    assert_eq!(
        engine.calls(),
        [
            "GET /version",
            "GET /info",
            "GET /containers/canoa-p7/json",
            &format!("GET /images/{IMAGE}/json"),
            "GET /volumes/canoa-home-7",
            "POST /volumes/create",
            "POST /containers/create",
            &format!("PUT /containers/{:064x}/archive", 1),
            &format!("POST /containers/{:064x}/start", 1),
            "GET /containers/canoa-p7/json",
        ]
    );
    let (body, libpod) = engine.created("canoa-p7").expect("created");
    assert!(!libpod, "Docker's own form");
    let host = &body["HostConfig"];
    assert_eq!(host["ReadonlyRootfs"], json!(true));
    assert_eq!(host["CapDrop"], json!(["ALL"]));
    assert_eq!(host["SecurityOpt"], json!(["no-new-privileges"]));
    assert_eq!(host["Memory"], json!(2_u64 << 30));
    assert_eq!(host["NanoCpus"], json!(2_000_000_000_i64));
    assert_eq!(host["PidsLimit"], json!(512));
    assert_eq!(host["CgroupParent"], "canoa.slice");
    assert_eq!(host["NetworkMode"], "canoa");
    assert_eq!(host["Mounts"][0]["Source"], "canoa-home-7");
    assert_eq!(body["Labels"]["canoa.dev/slot"], "7");
    assert_eq!(body["Labels"]["canoa.dev/person"], "uid:1007");
    assert_eq!(body["Labels"]["canoa.dev/portal"], "default");
    assert!(
        body["Cmd"].to_string().contains("--portal-idle\",\"600\""),
        "{}",
        body["Cmd"]
    );
    assert_eq!(engine.volumes(), ["canoa-home-7"]);
}

#[test]
fn the_key_reaches_the_container_only_as_a_file_the_person_reads() {
    let engine = remapped();
    let docker = controller(&engine, |_| {});
    docker
        .start(start_of(7, Rights::RootAlias), &canoa::reach::NoReach)
        .expect("a start");
    assert_eq!(
        engine.file_in("canoa-p7"),
        Some((
            String::from("/run/canoa/link.key"),
            String::from(KEY),
            0o400,
            0
        ))
    );
    for request in engine.requests() {
        if request.method == "PUT" {
            continue;
        }
        let text = String::from_utf8_lossy(&request.body).into_owned();
        assert!(
            !text.contains(KEY),
            "the key is in a {} {}",
            request.method,
            request.path
        );
        assert!(!request.query.contains(KEY));
    }
    let docker = controller(&engine, |_| {});
    let (_, _, _, owner) = {
        docker
            .stop(Stop::of("uid:1007", "ana", 7), &canoa::reach::NoReach)
            .expect("a stop");
        docker
            .start(start_of(7, Rights::Sudo), &canoa::reach::NoReach)
            .expect("a start");
        engine.file_in("canoa-p7").expect("the key")
    };
    assert_eq!(owner, 1000, "a person with sudo is user 1000 inside");
}

#[test]
fn a_start_that_fails_after_the_container_was_made_removes_it_and_keeps_the_volume() {
    let engine = remapped();
    let docker = controller(&engine, |_| {});
    engine.fail("POST", "/start", 500);
    let error = docker
        .start(start_of(7, Rights::RootAlias), &canoa::reach::NoReach)
        .expect_err("the engine refused");
    assert!(
        error.to_string().contains("starting the instance"),
        "{error}"
    );
    assert!(engine.containers().is_empty(), "nothing is left running");
    assert_eq!(
        engine.volumes(),
        ["canoa-home-7"],
        "the person's home stays"
    );
}

#[test]
fn a_container_that_ends_as_it_starts_is_not_reported_as_started() {
    let engine = remapped();
    let docker = controller(&engine, |_| {});
    engine.end_at_start();
    let error = docker
        .start(start_of(7, Rights::RootAlias), &canoa::reach::NoReach)
        .expect_err("it ended");
    assert_eq!(code(&error), Code::GUATIAO_ERR_GONE);
    assert!(engine.containers().is_empty());
}

#[test]
fn an_engine_that_cannot_keep_root_from_being_the_machines_is_refused_before_anything_is_made() {
    let engine = Standin::docker();
    engine.add_image(IMAGE);
    let docker = controller(&engine, |_| {});
    let error = docker
        .start(start_of(7, Rights::RootAlias), &canoa::reach::NoReach)
        .expect_err("no namespace");
    assert_eq!(code(&error), Code::GUATIAO_ERR_UNSUPPORTED);
    assert!(error.to_string().contains("userns-remap"), "{error}");
    assert!(
        !engine.calls().iter().any(|call| call.starts_with("POST")),
        "{:?}",
        engine.calls()
    );
}

#[test]
fn a_docker_with_a_remap_takes_a_range_it_cannot_give_one_person() {
    let engine = remapped();
    let docker = controller(&engine, |_| {});
    let mut start = start_of(7, Rights::RootAlias);
    start.id_map = Some(IdMap::new(0, 2_200_458_752, 65536));
    docker
        .start(start, &canoa::reach::NoReach)
        .expect("people share the daemon's range");
    let (body, libpod) = engine.created("canoa-p7").expect("created");
    assert!(!libpod && body.get("idmappings").is_none());
}

#[test]
fn podman_is_given_the_persons_range_through_its_own_create() {
    let engine = Standin::podman();
    engine.add_image(IMAGE);
    let docker = controller(&engine, |settings| {
        settings.engine = Some(String::from("podman"))
    });
    let mut start = start_of(7, Rights::RootAlias);
    start.id_map = Some(IdMap::new(0, 2_200_458_752, 65536));
    docker
        .start(start, &canoa::reach::NoReach)
        .expect("a start");
    let (body, libpod) = engine.created("canoa-p7").expect("created");
    assert!(libpod);
    assert_eq!(
        body["idmappings"]["UIDMap"],
        json!([{"container_id": 0, "host_id": 2_200_458_752_u64, "size": 65536}])
    );
    assert_eq!(body["userns"], json!({"nsmode": "private"}));
    assert_eq!(body["env"]["CANOA_USER"], "ana");
    assert!(
        engine
            .calls()
            .iter()
            .any(|call| call == "POST /libpod/containers/create"),
        "{:?}",
        engine.calls()
    );
}

#[test]
fn a_rootless_podman_counts_the_range_from_the_accounts_own() {
    let engine = Standin::podman().with_option("name=rootless");
    engine.add_image(IMAGE);
    let docker = controller(&engine, |_| {});
    let mut start = start_of(2, Rights::RootAlias);
    start.id_map = Some(IdMap::new(0, 2_200_131_072, 65536));
    docker
        .start(start, &canoa::reach::NoReach)
        .expect("a start");
    let (body, _) = engine.created("canoa-p2").expect("created");
    assert_eq!(
        body["idmappings"]["UIDMap"][0]["host_id"],
        json!(1 + 2 * 65536)
    );
}

#[test]
fn a_rootful_podman_with_no_range_for_the_person_is_refused() {
    let engine = Standin::podman();
    engine.add_image(IMAGE);
    let docker = controller(&engine, |_| {});
    let error = docker
        .start(start_of(7, Rights::RootAlias), &canoa::reach::NoReach)
        .expect_err("root would be the machine's");
    assert_eq!(code(&error), Code::GUATIAO_ERR_UNSUPPORTED);
    let docker_engine = Standin::docker();
    let wrong = controller(&docker_engine, |settings| {
        settings.engine = Some(String::from("podman"));
    });
    let error = wrong
        .start(start_of(7, Rights::RootAlias), &canoa::reach::NoReach)
        .expect_err("not Podman");
    assert!(error.to_string().contains("podman"), "{error}");
}

#[test]
fn an_image_is_pulled_only_when_the_setting_and_the_engine_say_so() {
    let engine = remapped();
    let never = controller(&engine, |settings| {
        settings.image = String::from("registry.example/other:1");
        settings.pull = String::from("never");
    });
    let error = never
        .start(start_of(7, Rights::RootAlias), &canoa::reach::NoReach)
        .expect_err("absent and never pulled");
    assert_eq!(code(&error), Code::GUATIAO_ERR_GONE);
    assert!(
        error.to_string().contains("registry.example/other:1"),
        "{error}"
    );

    let missing = controller(&engine, |settings| {
        settings.image = String::from("registry.example/other:1");
    });
    missing
        .start(start_of(7, Rights::RootAlias), &canoa::reach::NoReach)
        .expect("pulled");
    assert!(engine.has_image("registry.example/other:1"));
    let pulls = engine
        .requests()
        .into_iter()
        .filter(|each| each.path.ends_with("/images/create"))
        .collect::<Vec<_>>();
    assert_eq!(pulls.len(), 1);
    assert_eq!(
        pulls[0].query, "fromImage=registry.example/other&tag=1",
        "the name and the tag are told apart"
    );

    // A digest is a name whole, and an image the engine holds is not pulled again unless asked.
    missing
        .stop(Stop::of("uid:1007", "ana", 7), &canoa::reach::NoReach)
        .expect("stop");
    missing
        .start(start_of(7, Rights::RootAlias), &canoa::reach::NoReach)
        .expect("a start");
    let again = engine
        .requests()
        .into_iter()
        .filter(|each| each.path.ends_with("/images/create"))
        .count();
    assert_eq!(again, 1);
}

#[test]
fn a_pull_that_fails_after_it_began_is_the_engines_refusal() {
    let engine = remapped();
    engine.fail_pulls("manifest unknown");
    let docker = controller(&engine, |settings| settings.pull = String::from("always"));
    let error = docker
        .start(start_of(7, Rights::RootAlias), &canoa::reach::NoReach)
        .expect_err("the pull failed");
    assert!(error.to_string().contains("manifest unknown"), "{error}");
    assert!(engine.containers().is_empty());
}

#[test]
fn a_running_instance_with_the_same_key_is_left_and_one_with_another_is_made_again() {
    let engine = remapped();
    let docker = controller(&engine, |_| {});
    let first = docker
        .start(start_of(7, Rights::RootAlias), &canoa::reach::NoReach)
        .expect("a start");
    let made = engine
        .calls()
        .iter()
        .filter(|call| call.ends_with("containers/create"))
        .count();
    assert_eq!(made, 1);
    let second = docker
        .start(start_of(7, Rights::RootAlias), &canoa::reach::NoReach)
        .expect("a start");
    assert_eq!(first.link, second.link);
    assert_eq!(
        engine
            .calls()
            .iter()
            .filter(|call| call.ends_with("containers/create"))
            .count(),
        1,
        "the same key leaves the instance where it is"
    );
    let mut other = start_of(7, Rights::RootAlias);
    other.secret = Some(canoa::instance_controller::LinkSecret::new("cd".repeat(32)));
    docker
        .start(other, &canoa::reach::NoReach)
        .expect("a start with a new key");
    assert_eq!(
        engine
            .calls()
            .iter()
            .filter(|call| call.ends_with("containers/create"))
            .count(),
        2
    );
    assert_eq!(
        engine.file_in("canoa-p7").map(|file| file.1),
        Some("cd".repeat(32))
    );
}

#[test]
fn what_another_portal_or_person_made_under_the_name_is_not_touched() {
    let engine = remapped();
    let theirs = controller(&engine, |settings| settings.portal_id = String::from("lab"));
    assert_eq!(theirs.list(&canoa::reach::NoReach).expect("list"), []);
    let docker = controller(&engine, |_| {});
    docker
        .start(start_of(7, Rights::RootAlias), &canoa::reach::NoReach)
        .expect("a start");
    assert_eq!(
        theirs
            .list(&canoa::reach::NoReach)
            .expect("another portal's list"),
        [],
        "not this portal's"
    );
    assert_eq!(docker.list(&canoa::reach::NoReach).expect("list").len(), 1);
    // Another person's key under the same slot is never taken for the person's.
    let error = docker
        .stop(Stop::of("uid:9999", "ana", 7), &canoa::reach::NoReach)
        .expect_err("another person's");
    assert_eq!(code(&error), Code::GUATIAO_ERR_BAD_VALUE);
    assert!(engine.running("canoa-p7"));
    // A portal of its own id names its own containers.
    theirs
        .start(start_of(7, Rights::RootAlias), &canoa::reach::NoReach)
        .expect("a start");
    assert!(engine.running("canoa-lab-p7"));
    assert!(engine.running("canoa-p7"));
}

#[test]
fn a_host_that_ended_by_itself_is_exited_and_a_stop_frees_its_name_and_keeps_the_home() {
    let engine = remapped();
    let docker = controller(&engine, |_| {});
    docker
        .start(start_of(7, Rights::RootAlias), &canoa::reach::NoReach)
        .expect("a start");
    let status = docker
        .status(StatusOf::of("uid:1007", "ana", 7), &canoa::reach::NoReach)
        .expect("status");
    assert_eq!(status.state, State::Running);
    assert_eq!(status.secret.expect("the key is read back").hex, KEY);
    assert_eq!(status.since_unix, Some(1_796_034_030));
    assert_eq!(
        status.activity, None::<Activity>,
        "the host is asked, not the engine"
    );
    engine.exit("canoa-p7", 0);
    let status = docker
        .status(StatusOf::of("uid:1007", "ana", 7), &canoa::reach::NoReach)
        .expect("status");
    assert_eq!(status.state, State::Exited { code: Some(0) });
    assert_eq!(status.link, None);
    assert!(matches!(
        docker.list(&canoa::reach::NoReach).expect("list")[0].state,
        State::Exited { .. }
    ));
    docker
        .stop(Stop::of("uid:1007", "ana", 7), &canoa::reach::NoReach)
        .expect("a stop");
    assert!(engine.containers().is_empty());
    assert_eq!(engine.volumes(), ["canoa-home-7"]);
    let status = docker
        .status(StatusOf::of("uid:1007", "ana", 7), &canoa::reach::NoReach)
        .expect("status");
    assert_eq!(status.state, State::Absent);
    assert!(status.storage.expect("storage").exists, "the home is kept");
}

#[test]
fn a_home_kept_with_no_instance_is_listed_and_removed_only_when_nothing_runs_on_it() {
    let engine = remapped();
    let docker = controller(&engine, |_| {});
    docker
        .start(start_of(7, Rights::RootAlias), &canoa::reach::NoReach)
        .expect("a start");
    let error = docker
        .remove_storage(
            RemoveStorage::of("uid:1007", "ana", 7),
            &canoa::reach::NoReach,
        )
        .expect_err("it runs");
    assert_eq!(code(&error), Code::GUATIAO_ERR_BAD_VALUE);
    docker
        .stop(Stop::of("uid:1007", "ana", 7), &canoa::reach::NoReach)
        .expect("a stop");
    let listed = docker.list(&canoa::reach::NoReach).expect("list");
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].state, State::Absent);
    assert_eq!((listed[0].slot, listed[0].name.as_str()), (7, "ana"));
    docker
        .remove_storage(
            RemoveStorage::of("uid:1007", "ana", 7),
            &canoa::reach::NoReach,
        )
        .expect("removed");
    assert!(engine.volumes().is_empty());
    let error = docker
        .remove_storage(
            RemoveStorage::of("uid:1007", "ana", 7),
            &canoa::reach::NoReach,
        )
        .expect_err("nothing there");
    assert_eq!(code(&error), Code::GUATIAO_ERR_NOT_FOUND);
}

#[test]
fn an_exited_instance_does_not_keep_the_home_from_being_removed() {
    let engine = remapped();
    let docker = controller(&engine, |_| {});
    docker
        .start(start_of(7, Rights::RootAlias), &canoa::reach::NoReach)
        .expect("a start");
    engine.exit("canoa-p7", 0);
    docker
        .remove_storage(
            RemoveStorage::of("uid:1007", "ana", 7),
            &canoa::reach::NoReach,
        )
        .expect("removed with the ended instance");
    assert!(engine.containers().is_empty() && engine.volumes().is_empty());
}

#[test]
fn an_instance_store_has_no_named_volume_and_may_live_in_memory() {
    let engine = remapped();
    let docker = controller(&engine, |settings| settings.instance_memory = true);
    let mut start = start_of(7, Rights::RootAlias);
    start.storage = Storage::Instance;
    start.storage_bytes = Some(256 << 20);
    docker
        .start(start, &canoa::reach::NoReach)
        .expect("a start");
    assert!(engine.volumes().is_empty());
    let (body, _) = engine.created("canoa-p7").expect("created");
    let mount = &body["HostConfig"]["Mounts"][0];
    assert_eq!(mount["Type"], "tmpfs");
    assert_eq!(mount["TmpfsOptions"]["SizeBytes"], json!(256_u64 << 20));
    assert_eq!(body["Labels"]["canoa.dev/storage"], "instance");
    let status = docker
        .status(StatusOf::of("uid:1007", "ana", 7), &canoa::reach::NoReach)
        .expect("status");
    assert_eq!(status.storage.expect("storage").kind, Storage::Instance);
}

#[test]
fn with_no_network_the_port_is_published_on_loopback_and_the_link_is_the_one_the_engine_chose() {
    let engine = remapped();
    let docker = controller(&engine, |settings| settings.network = String::new());
    let started = docker
        .start(start_of(7, Rights::RootAlias), &canoa::reach::NoReach)
        .expect("a start");
    let Link::Tcp { address, port } = started.link else {
        panic!("a TCP link");
    };
    assert_eq!(address, "127.0.0.1");
    assert!(port >= 40_000);
    let (body, _) = engine.created("canoa-p7").expect("created");
    assert_eq!(
        body["HostConfig"]["PortBindings"],
        json!({"7870/tcp": [{"HostIp": "127.0.0.1", "HostPort": ""}]})
    );
}

#[test]
fn a_start_with_no_key_or_a_name_a_container_cannot_carry_is_refused() {
    let engine = remapped();
    let docker = controller(&engine, |_| {});
    let mut keyless = start_of(7, Rights::RootAlias);
    keyless.secret = None;
    assert_eq!(
        code(
            &docker
                .start(keyless, &canoa::reach::NoReach)
                .expect_err("no key")
        ),
        Code::GUATIAO_ERR_BAD_VALUE
    );
    let mut short = start_of(7, Rights::RootAlias);
    short.secret = Some(canoa::instance_controller::LinkSecret::new("abcd"));
    assert!(docker.start(short, &canoa::reach::NoReach).is_err());
    let mut named = start_of(7, Rights::RootAlias);
    named.person.name = String::from("a b; rm");
    assert!(docker.start(named, &canoa::reach::NoReach).is_err());
    assert!(engine.calls().iter().all(|call| call.starts_with("GET")));
}

#[test]
fn an_engine_that_cannot_be_reached_is_gone_and_one_that_refuses_is_not() {
    let nowhere = controller(&remapped(), |settings| {
        settings.address = Some(String::from("tcp://127.0.0.1:1"));
        settings.timeout_seconds = 1;
    });
    let error = nowhere
        .list(&canoa::reach::NoReach)
        .expect_err("nothing listens");
    assert_eq!(code(&error), Code::GUATIAO_ERR_GONE);
    let engine = remapped();
    engine.fail("GET", "/containers/json", 500);
    let error = controller(&engine, |_| {})
        .list(&canoa::reach::NoReach)
        .expect_err("refused");
    assert_eq!(code(&error), Code::GUATIAO_ERR_INTERNAL);
}

#[cfg(unix)]
#[test]
fn the_engine_is_reached_over_its_unix_socket_too() {
    let folder = std::env::temp_dir().join(format!("canoa-containers-{}", std::process::id()));
    std::fs::create_dir_all(&folder).expect("a folder");
    let path = folder.join("engine.sock");
    let engine = Standin::docker_on_socket(&path);
    engine.add_image(IMAGE);
    let docker = controller(&engine, |settings| {
        settings.address = None;
        settings.socket = Some(path.to_string_lossy().into_owned());
    });
    assert_eq!(docker.list(&canoa::reach::NoReach).expect("list"), []);
    assert!(engine.calls().contains(&String::from("GET /volumes")));
    drop(engine);
    let _ = std::fs::remove_dir(&folder);
}

/// Needs a Docker or Podman engine that can run the image named by `CANOA_TEST_CONTAINER_IMAGE`: its address in
/// `CANOA_TEST_CONTAINER_ADDRESS`. Containers and volumes are named for a slot no person has.
#[test]
#[ignore = "needs a Docker or Podman engine: CANOA_TEST_CONTAINER_ADDRESS and CANOA_TEST_CONTAINER_IMAGE"]
fn a_real_engine_runs_the_instance_and_keeps_the_home() {
    let address = std::env::var("CANOA_TEST_CONTAINER_ADDRESS").expect("the engine's address");
    let image = std::env::var("CANOA_TEST_CONTAINER_IMAGE").expect("an image");
    let mut settings = DockerSettings::new(image);
    settings.address = Some(address);
    settings.portal_id = String::from("test");
    settings.pull = String::from("never");
    let docker = Docker::from(settings);
    canoa::instance_controller::contract::check(&docker, 4_000_000, 4_000_000);
}

/// As the test above, with the person's ids mapped, and what the engine did read back from inside the container through the
/// `podman` program named by `CANOA_TEST_CONTAINER_PROGRAM`.
#[test]
#[ignore = "needs a Podman engine: CANOA_TEST_CONTAINER_ADDRESS, CANOA_TEST_CONTAINER_IMAGE and CANOA_TEST_CONTAINER_PROGRAM"]
fn a_real_podman_maps_the_persons_ids_and_the_key_and_home_belong_to_them() {
    let address = std::env::var("CANOA_TEST_CONTAINER_ADDRESS").expect("the engine's address");
    let image = std::env::var("CANOA_TEST_CONTAINER_IMAGE").expect("an image");
    let program = std::env::var("CANOA_TEST_CONTAINER_PROGRAM").expect("the podman program");
    let mut settings = DockerSettings::new(image);
    settings.address = Some(address);
    settings.portal_id = String::from("test");
    settings.pull = String::from("never");
    let docker = Docker::from(settings);
    let mut person = Person::new("uid:77", "probe", 1);
    person.rights = Rights::RootAlias;
    let mut start = Start::new(person);
    start.secret = Some(canoa::instance_controller::LinkSecret::new(KEY));
    start.id_map = Some(IdMap::new(0, 0, 1000));
    start.limits.memory_bytes = Some(256 << 20);
    start.limits.pids = Some(100);
    start.limits.cpu_millis = Some(500);
    let run = |words: &[&str]| {
        let out = std::process::Command::new(&program)
            .args(words)
            .output()
            .expect("the podman program runs");
        format!(
            "{}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        )
    };
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let started = docker
            .start(start.clone(), &canoa::reach::NoReach)
            .expect("a start");
        println!("link {:?}", started.link);
        println!(
            "uid_map: {}",
            run(&["exec", "canoa-test-p1", "cat", "/proc/self/uid_map"])
        );
        println!(
            "key: {}",
            run(&[
                "exec",
                "canoa-test-p1",
                "stat",
                "-c",
                "%a %u %g %n",
                "/run/canoa/link.key"
            ])
        );
        println!(
            "home: {}",
            run(&[
                "exec",
                "canoa-test-p1",
                "stat",
                "-c",
                "%a %u %g %n",
                "/home/probe"
            ])
        );
        println!(
            "inspect: {}",
            run(&[
                "inspect",
                "canoa-test-p1",
                "--format",
                "{{.HostConfig.ReadonlyRootfs}} {{.HostConfig.CapAdd}} {{.HostConfig.SecurityOpt}} mem={{.HostConfig.Memory}} pids={{.HostConfig.PidsLimit}} cpu={{.HostConfig.NanoCpus}} {{.HostConfig.RestartPolicy.Name}} {{.Config.Labels}}"
            ])
        );
        let status = docker
            .status(StatusOf::of("uid:77", "probe", 1), &canoa::reach::NoReach)
            .expect("status");
        assert_eq!(status.secret.expect("the key is read back").hex, KEY);
    }));
    let _ = docker.stop(Stop::of("uid:77", "probe", 1), &canoa::reach::NoReach);
    let _ = docker.remove_storage(
        RemoveStorage::of("uid:77", "probe", 1),
        &canoa::reach::NoReach,
    );
    if let Err(panic) = result {
        std::panic::resume_unwind(panic);
    }
}
