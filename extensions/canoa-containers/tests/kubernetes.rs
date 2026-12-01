//! The `kubernetes` controller against a stand-in cluster API on loopback: what it asks a cluster for, in what order, what it cleans up
//! when a start fails, what it refuses a cluster that cannot keep a person's root from being the node's, which token and certificates
//! it reaches the API with, and that the `Role` its manifest grants is enough.
#![cfg(feature = "standin")]
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "tests name what they use from std"
)]

use std::path::PathBuf;

use canoa::instance_controller::{
    InstanceController as _, Link, LinkSecret, Person, RemoveStorage, Rights, Start, State,
    StatusOf, Stop,
};
use canoa_containers::kube_standin::{KubeStandin, Pki};
use canoa_containers::{Kubernetes, KubernetesSettings, RBAC_RULES};
use coqui_acp_api::guatiao::Status as Code;
use data_encoding::BASE64;
use serde_json::json;

const IMAGE: &str = "registry.example/canoa@sha256:0123";
const KEY: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

fn controller(cluster: &KubeStandin, change: impl FnOnce(&mut KubernetesSettings)) -> Kubernetes {
    let mut settings = KubernetesSettings::new(IMAGE);
    settings.api = Some(cluster.url());
    settings.timeout_seconds = 5;
    settings.start_seconds = 5;
    change(&mut settings);
    Kubernetes::from(settings)
}

fn start_of(slot: u32, rights: Rights) -> Start {
    let mut person = Person::new(format!("uid:{}", 1000 + slot), "ana", slot);
    person.rights = rights;
    let mut start = Start::new(person);
    start.secret = Some(LinkSecret::new(KEY));
    start.idle_seconds = 600;
    start
}

fn code(error: &coqui_acp_api::guatiao::library::ProviderError) -> Code {
    error.status
}

/// A folder of the test's own, removed by the test.
struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("canoa-kube-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&path).expect("a folder");
        Self(path)
    }

    fn file(&self, name: &str, text: &str) -> String {
        let path = self.0.join(name);
        std::fs::write(&path, text).expect("a file");
        path.to_string_lossy().into_owned()
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        if let Ok(entries) = std::fs::read_dir(&self.0) {
            for entry in entries.flatten() {
                let _ = std::fs::remove_file(entry.path());
            }
        }
        let _ = std::fs::remove_dir(&self.0);
    }
}

#[test]
fn the_contract_every_controller_keeps_holds_for_a_pod_per_person() {
    let cluster = KubeStandin::new();
    let kube = controller(&cluster, |_| {});
    canoa::instance_controller::contract::check(&kube, 5, 1005);
}

#[test]
fn a_start_asks_the_cluster_in_order_and_what_it_makes_is_hardened() {
    let cluster = KubeStandin::new();
    let kube = controller(&cluster, |settings| {
        settings.storage_class = Some(String::from("fast"));
        settings.runtime_class = Some(String::from("gvisor"));
        settings.node_selector = vec![String::from("pool=people")];
        settings.tolerations = vec![String::from("dedicated=canoa:NoSchedule")];
        settings.pull_secret = Some(String::from("registry"));
        settings.labels = vec![String::from("team=red")];
    });
    let mut start = start_of(7, Rights::RootAlias);
    start.limits.cpu_millis = Some(2000);
    start.limits.memory_bytes = Some(2 << 30);
    start.storage_bytes = Some(10 << 30);
    let started = kube.start(start, &canoa::reach::NoReach).expect("a start");
    let address = cluster.pod("canoa-p7").expect("a pod")["status"]["podIP"]
        .as_str()
        .expect("an address")
        .to_owned();
    assert_eq!(
        started.link,
        Link::Tcp {
            address,
            port: 7870
        }
    );
    assert_eq!(
        cluster.calls(),
        [
            "GET /pods/canoa-p7",
            "DELETE /secrets/canoa-link-7",
            "GET /persistentvolumeclaims/canoa-home-7",
            "POST /persistentvolumeclaims",
            "POST /secrets",
            "POST /pods",
            "GET /pods/canoa-p7",
        ]
    );
    let pod = cluster.pod("canoa-p7").expect("a pod");
    let spec = &pod["spec"];
    assert_eq!(spec["hostUsers"], json!(false));
    assert_eq!(spec["restartPolicy"], "OnFailure");
    assert_eq!(spec["runtimeClassName"], "gvisor");
    assert_eq!(spec["nodeSelector"], json!({"pool": "people"}));
    assert_eq!(spec["imagePullSecrets"], json!([{"name": "registry"}]));
    assert_eq!(spec["tolerations"][0]["key"], "dedicated");
    assert_eq!(spec["automountServiceAccountToken"], json!(false));
    let container = &spec["containers"][0];
    assert_eq!(container["image"], IMAGE);
    assert_eq!(container["imagePullPolicy"], "IfNotPresent");
    assert_eq!(
        container["resources"]["limits"],
        json!({"cpu": "2000m", "memory": "2147483648"})
    );
    assert_eq!(
        container["securityContext"]["readOnlyRootFilesystem"],
        json!(true)
    );
    assert_eq!(
        container["securityContext"]["capabilities"]["drop"],
        json!(["ALL"])
    );
    assert_eq!(pod["metadata"]["labels"]["canoa.dev/slot"], "7");
    assert_eq!(pod["metadata"]["labels"]["canoa.dev/portal"], "default");
    assert_eq!(pod["metadata"]["labels"]["team"], "red");
    assert_eq!(
        pod["metadata"]["annotations"]["canoa.dev/person"],
        "uid:1007"
    );
    assert!(
        container["args"]
            .to_string()
            .contains("\"--portal-idle\",\"600\""),
        "{}",
        container["args"]
    );
    assert_eq!(cluster.claims(), ["canoa-home-7"]);
    let requests = cluster.requests();
    let claim = requests
        .iter()
        .find(|request| {
            request.path.ends_with("/persistentvolumeclaims") && request.method == "POST"
        })
        .and_then(|request| request.json())
        .expect("a claim");
    assert_eq!(claim["spec"]["storageClassName"], "fast");
    assert_eq!(
        claim["spec"]["resources"]["requests"]["storage"],
        "10737418240"
    );
    assert!(
        requests
            .iter()
            .all(|request| request.path.starts_with("/api/v1/namespaces/canoa-people/")),
        "everything is in the people's namespace"
    );
}

#[test]
fn the_key_reaches_the_pod_only_as_a_secret_the_pod_mounts() {
    let cluster = KubeStandin::new();
    let kube = controller(&cluster, |_| {});
    kube.start(start_of(7, Rights::RootAlias), &canoa::reach::NoReach)
        .expect("a start");
    assert_eq!(cluster.secret_text("canoa-link-7").as_deref(), Some(KEY));
    for request in cluster.requests() {
        let body = String::from_utf8_lossy(&request.body).into_owned();
        let secret_post = request.method == "POST" && request.path.ends_with("/secrets");
        if secret_post {
            assert!(body.contains(&BASE64.encode(KEY.as_bytes())));
        } else {
            assert!(!body.contains(KEY), "{} {}", request.method, request.path);
            assert!(!body.contains(&BASE64.encode(KEY.as_bytes())));
        }
        assert!(!request.query.contains(KEY));
    }
    let pod = cluster.pod("canoa-p7").expect("a pod");
    assert_eq!(
        pod["spec"]["volumes"][3]["secret"]["secretName"],
        "canoa-link-7"
    );
    assert_eq!(pod["spec"]["volumes"][3]["secret"]["defaultMode"], 0o400);
    let status = kube
        .status(StatusOf::of("uid:1007", "ana", 7), &canoa::reach::NoReach)
        .expect("status");
    assert_eq!(
        status.secret.expect("the key is read back").hex,
        KEY,
        "a portal that started again recovers the link"
    );
}

#[test]
fn a_person_with_sudo_has_a_key_their_group_reads() {
    let cluster = KubeStandin::new();
    let kube = controller(&cluster, |_| {});
    kube.start(start_of(7, Rights::Sudo), &canoa::reach::NoReach)
        .expect("a start");
    let pod = cluster.pod("canoa-p7").expect("a pod");
    assert_eq!(pod["spec"]["securityContext"]["fsGroup"], 1000);
    assert_eq!(pod["spec"]["volumes"][3]["secret"]["defaultMode"], 0o440);
    assert_eq!(
        pod["spec"]["containers"][0]["securityContext"]["allowPrivilegeEscalation"],
        json!(true)
    );
}

#[test]
fn a_start_that_fails_after_the_pod_was_asked_for_removes_it_and_keeps_the_claim() {
    let cluster = KubeStandin::new();
    let kube = controller(&cluster, |_| {});
    cluster.fail("POST", "/pods", 500);
    let error = kube
        .start(start_of(7, Rights::RootAlias), &canoa::reach::NoReach)
        .expect_err("the cluster refused");
    assert!(error.to_string().contains("making the instance"), "{error}");
    assert!(cluster.pods().is_empty());
    assert!(cluster.secrets().is_empty(), "the key is not left behind");
    assert_eq!(
        cluster.claims(),
        ["canoa-home-7"],
        "the person's home stays"
    );
}

#[test]
fn an_image_a_node_will_not_pull_is_said_with_its_name() {
    let cluster = KubeStandin::new();
    cluster.waiting("ErrImageNeverPull", "Container image is not present");
    let kube = controller(&cluster, |settings| settings.pull = String::from("never"));
    let error = kube
        .start(start_of(7, Rights::RootAlias), &canoa::reach::NoReach)
        .expect_err("no image");
    assert_eq!(code(&error), Code::GUATIAO_ERR_GONE);
    assert!(error.to_string().contains(IMAGE), "{error}");
    assert!(error.to_string().contains("pull is never"), "{error}");
    assert!(cluster.pods().is_empty());
    assert!(cluster.secrets().is_empty());
    let pod_call = cluster
        .requests()
        .into_iter()
        .find(|request| request.method == "POST" && request.path.ends_with("/pods"))
        .and_then(|request| request.json())
        .expect("a pod was asked for");
    assert_eq!(
        pod_call["spec"]["containers"][0]["imagePullPolicy"],
        "Never"
    );
}

#[test]
fn a_pod_that_never_runs_is_given_up_on_and_removed() {
    let cluster = KubeStandin::new();
    cluster.stay_pending();
    let kube = controller(&cluster, |settings| settings.start_seconds = 1);
    let error = kube
        .start(start_of(7, Rights::RootAlias), &canoa::reach::NoReach)
        .expect_err("it never ran");
    assert_eq!(code(&error), Code::GUATIAO_ERR_GONE);
    assert!(error.to_string().contains("within 1 seconds"), "{error}");
    assert!(cluster.pods().is_empty());
    assert!(cluster.secrets().is_empty());
    assert_eq!(cluster.claims(), ["canoa-home-7"]);
}

#[test]
fn a_cluster_that_keeps_no_user_namespace_is_refused_and_nothing_is_left() {
    let cluster = KubeStandin::new();
    cluster.drop_host_users();
    let kube = controller(&cluster, |_| {});
    let error = kube
        .start(start_of(7, Rights::RootAlias), &canoa::reach::NoReach)
        .expect_err("root would be the node's");
    assert_eq!(code(&error), Code::GUATIAO_ERR_UNSUPPORTED);
    assert!(error.to_string().contains("hostUsers"), "{error}");
    assert!(cluster.pods().is_empty());
    assert!(cluster.secrets().is_empty());
}

#[test]
fn a_running_instance_with_the_same_key_is_left_and_one_with_another_is_made_again() {
    let cluster = KubeStandin::new();
    let kube = controller(&cluster, |_| {});
    let first = kube
        .start(start_of(7, Rights::RootAlias), &canoa::reach::NoReach)
        .expect("a start")
        .link;
    let before = cluster.calls().len();
    let again = kube
        .start(start_of(7, Rights::RootAlias), &canoa::reach::NoReach)
        .expect("a second start")
        .link;
    assert_eq!(again, first);
    let calls = cluster.calls();
    assert!(
        calls[before..].iter().all(|call| call.starts_with("GET")),
        "{calls:?}"
    );
    let mut other = start_of(7, Rights::RootAlias);
    other.secret = Some(LinkSecret::new("f".repeat(64)));
    kube.start(other, &canoa::reach::NoReach)
        .expect("a start with another key");
    assert!(
        cluster.calls()[before..]
            .iter()
            .any(|call| call == "DELETE /pods/canoa-p7")
    );
    assert_eq!(
        cluster.secret_text("canoa-link-7"),
        Some("f".repeat(64)),
        "the key is the new one"
    );
}

#[test]
fn what_another_person_made_under_the_name_is_not_touched() {
    let cluster = KubeStandin::new();
    let kube = controller(&cluster, |_| {});
    kube.start(start_of(7, Rights::RootAlias), &canoa::reach::NoReach)
        .expect("a start");
    let mut stranger = start_of(7, Rights::RootAlias);
    stranger.person = Person::new("uid:99", "bob", 7);
    let error = kube
        .start(stranger, &canoa::reach::NoReach)
        .expect_err("not theirs");
    assert_eq!(code(&error), Code::GUATIAO_ERR_BAD_VALUE);
    assert!(
        kube.stop(Stop::of("uid:99", "bob", 7), &canoa::reach::NoReach)
            .is_err()
    );
    assert_eq!(
        cluster.pods(),
        ["canoa-p7"],
        "nothing of the first was touched"
    );
}

#[test]
fn a_host_that_ended_by_itself_is_exited_and_a_stop_frees_its_name_and_keeps_the_home() {
    let cluster = KubeStandin::new();
    let kube = controller(&cluster, |_| {});
    kube.start(start_of(7, Rights::RootAlias), &canoa::reach::NoReach)
        .expect("a start");
    let status = kube
        .status(StatusOf::of("uid:1007", "ana", 7), &canoa::reach::NoReach)
        .expect("status");
    assert_eq!(status.state, State::Running);
    assert_eq!(status.since_unix, Some(1_796_034_030));
    assert_eq!(status.activity, None, "the host is asked, not the cluster");
    cluster.exit("canoa-p7", 0);
    let status = kube
        .status(StatusOf::of("uid:1007", "ana", 7), &canoa::reach::NoReach)
        .expect("status");
    assert_eq!(status.state, State::Exited { code: Some(0) });
    assert_eq!(status.link, None);
    cluster.exit("canoa-p7", 75);
    assert_eq!(
        kube.status(StatusOf::of("uid:1007", "ana", 7), &canoa::reach::NoReach)
            .expect("status")
            .state,
        State::Exited { code: Some(75) }
    );
    kube.stop(Stop::of("uid:1007", "ana", 7), &canoa::reach::NoReach)
        .expect("a stop");
    assert!(cluster.pods().is_empty());
    assert!(cluster.secrets().is_empty());
    assert_eq!(cluster.claims(), ["canoa-home-7"]);
    let status = kube
        .status(StatusOf::of("uid:1007", "ana", 7), &canoa::reach::NoReach)
        .expect("status");
    assert_eq!(status.state, State::Absent);
    assert!(status.storage.expect("storage").exists, "the home is kept");
}

#[test]
fn a_home_kept_with_no_instance_is_listed_and_removed_only_when_nothing_runs_on_it() {
    let cluster = KubeStandin::new();
    let kube = controller(&cluster, |_| {});
    kube.start(start_of(7, Rights::RootAlias), &canoa::reach::NoReach)
        .expect("a start");
    let refused = kube
        .remove_storage(
            RemoveStorage::of("uid:1007", "ana", 7),
            &canoa::reach::NoReach,
        )
        .expect_err("it runs");
    assert_eq!(code(&refused), Code::GUATIAO_ERR_BAD_VALUE);
    cluster.exit("canoa-p7", 0);
    // An instance that ended and is still there holds the claim.
    kube.remove_storage(
        RemoveStorage::of("uid:1007", "ana", 7),
        &canoa::reach::NoReach,
    )
    .expect("removed");
    assert!(cluster.pods().is_empty());
    assert!(cluster.claims().is_empty());
    assert!(cluster.secrets().is_empty());
    let gone = kube
        .remove_storage(
            RemoveStorage::of("uid:1007", "ana", 7),
            &canoa::reach::NoReach,
        )
        .expect_err("nothing left");
    assert_eq!(code(&gone), Code::GUATIAO_ERR_NOT_FOUND);

    kube.start(start_of(8, Rights::RootAlias), &canoa::reach::NoReach)
        .expect("a start");
    kube.stop(Stop::of("uid:1008", "ana", 8), &canoa::reach::NoReach)
        .expect("a stop");
    let listed = kube.list(&canoa::reach::NoReach).expect("list");
    assert_eq!(listed.len(), 1);
    assert_eq!(
        (
            listed[0].person_key.as_str(),
            listed[0].name.as_str(),
            listed[0].slot
        ),
        ("uid:1008", "ana", 8)
    );
    assert_eq!(listed[0].state, State::Absent);
}

#[test]
fn another_portals_pods_are_not_listed_or_touched() {
    let cluster = KubeStandin::new();
    let ours = controller(&cluster, |_| {});
    let theirs = controller(&cluster, |settings| {
        settings.portal_id = String::from("lab")
    });
    ours.start(start_of(7, Rights::RootAlias), &canoa::reach::NoReach)
        .expect("ours");
    theirs
        .start(start_of(7, Rights::RootAlias), &canoa::reach::NoReach)
        .expect("theirs");
    assert_eq!(cluster.pods(), ["canoa-lab-p7", "canoa-p7"]);
    assert_eq!(ours.list(&canoa::reach::NoReach).expect("list").len(), 1);
    assert_eq!(theirs.list(&canoa::reach::NoReach).expect("list").len(), 1);
    theirs
        .stop(Stop::of("uid:1007", "ana", 7), &canoa::reach::NoReach)
        .expect("stop");
    assert_eq!(cluster.pods(), ["canoa-p7"]);
}

#[test]
fn an_instance_store_has_no_claim_and_may_live_in_memory() {
    let cluster = KubeStandin::new();
    let kube = controller(&cluster, |settings| settings.instance_memory = true);
    let mut start = start_of(7, Rights::RootAlias);
    start.storage = canoa::instance_controller::Storage::Instance;
    start.storage_bytes = Some(1 << 30);
    kube.start(start, &canoa::reach::NoReach).expect("a start");
    assert!(cluster.claims().is_empty());
    assert!(
        !cluster
            .calls()
            .iter()
            .any(|call| call.contains("persistentvolumeclaims")),
        "{:?}",
        cluster.calls()
    );
    let pod = cluster.pod("canoa-p7").expect("a pod");
    assert_eq!(
        pod["spec"]["volumes"][0],
        json!({"name": "home", "emptyDir": {"medium": "Memory", "sizeLimit": "1073741824"}})
    );
    assert_eq!(pod["metadata"]["labels"]["canoa.dev/storage"], "instance");
}

#[test]
fn a_start_with_no_key_or_a_name_a_pod_cannot_carry_is_refused() {
    let cluster = KubeStandin::new();
    let kube = controller(&cluster, |_| {});
    let mut start = start_of(7, Rights::RootAlias);
    start.secret = None;
    assert_eq!(
        code(
            &kube
                .start(start, &canoa::reach::NoReach)
                .expect_err("no key")
        ),
        Code::GUATIAO_ERR_BAD_VALUE
    );
    let mut start = start_of(7, Rights::RootAlias);
    start.person.name = String::from("a b");
    assert_eq!(
        code(
            &kube
                .start(start, &canoa::reach::NoReach)
                .expect_err("a name with a space")
        ),
        Code::GUATIAO_ERR_BAD_VALUE
    );
    let mut start = start_of(7, Rights::RootAlias);
    start.secret = Some(LinkSecret::new("short"));
    assert!(kube.start(start, &canoa::reach::NoReach).is_err());
    assert!(
        cluster.calls().is_empty(),
        "nothing was asked of the cluster"
    );
}

#[test]
fn a_cluster_that_cannot_be_reached_is_gone_and_one_that_refuses_is_not() {
    let nowhere = controller(&KubeStandin::new(), |settings| {
        settings.api = Some(String::from("http://127.0.0.1:1"));
        settings.timeout_seconds = 1;
    });
    let error = nowhere
        .list(&canoa::reach::NoReach)
        .expect_err("nothing listens");
    assert_eq!(code(&error), Code::GUATIAO_ERR_GONE);
    let cluster = KubeStandin::new();
    cluster.fail("GET", "/pods", 500);
    let error = controller(&cluster, |_| {})
        .list(&canoa::reach::NoReach)
        .expect_err("refused");
    assert_eq!(code(&error), Code::GUATIAO_ERR_INTERNAL);
    let cluster = KubeStandin::new();
    cluster.fail("GET", "/pods", 429);
    let error = controller(&cluster, |_| {})
        .list(&canoa::reach::NoReach)
        .expect_err("too busy");
    assert_eq!(code(&error), Code::GUATIAO_ERR_GONE);
}

#[test]
fn the_role_the_manifest_grants_is_enough_and_a_missing_rule_is_seen() {
    let cluster = KubeStandin::new();
    cluster.role(RBAC_RULES);
    let kube = controller(&cluster, |_| {});
    canoa::instance_controller::contract::check(&kube, 5, 1005);
    // And a person who ended, a restart of the same person, a list and a stop of nothing: all inside the same rules.
    kube.start(start_of(6, Rights::RootAlias), &canoa::reach::NoReach)
        .expect("a start");
    cluster.exit("canoa-p6", 0);
    kube.start(start_of(6, Rights::RootAlias), &canoa::reach::NoReach)
        .expect("a restart");
    kube.list(&canoa::reach::NoReach).expect("a list");
    kube.stop(Stop::of("uid:1006", "ana", 6), &canoa::reach::NoReach)
        .expect("a stop");
    kube.remove_storage(
        RemoveStorage::of("uid:1006", "ana", 6),
        &canoa::reach::NoReach,
    )
    .expect("removal");
    assert!(
        !cluster
            .requests()
            .iter()
            .any(|request| request.path.contains("/exec")),
        "no pods/exec"
    );

    // The control: a role without the right to delete secrets makes a stop fail, so the check above can fail.
    let narrow = KubeStandin::new();
    narrow.role(&[
        ("pods", &["get", "list", "create", "delete"]),
        ("secrets", &["get", "create"]),
        (
            "persistentvolumeclaims",
            &["get", "list", "create", "delete"],
        ),
    ]);
    let kube = controller(&narrow, |_| {});
    let error = kube
        .start(start_of(7, Rights::RootAlias), &canoa::reach::NoReach)
        .expect_err("a first start already clears a stale key");
    assert!(error.to_string().contains("forbidden"), "{error}");
}

#[test]
fn the_token_is_read_again_for_every_request_and_a_wrong_one_is_refused() {
    let folder = Folder::new("token");
    let token = folder.file("token", "one\n");
    let cluster = KubeStandin::new();
    cluster.require_token("one");
    let kube = controller(&cluster, |settings| {
        settings.token_file = Some(token.clone());
    });
    kube.list(&canoa::reach::NoReach).expect("the first token");
    cluster.require_token("two");
    let error = kube
        .list(&canoa::reach::NoReach)
        .expect_err("the cluster moved on");
    assert!(error.to_string().contains("401"), "{error}");
    folder.file("token", "two");
    kube.list(&canoa::reach::NoReach)
        .expect("the rotated token");
    let sent: Vec<Option<String>> = cluster
        .requests()
        .into_iter()
        .map(|request| request.authorization)
        .collect();
    assert_eq!(sent.first(), Some(&Some(String::from("Bearer one"))));
    assert_eq!(sent.last(), Some(&Some(String::from("Bearer two"))));
    let missing = controller(&cluster, |settings| {
        settings.token_file = Some(folder.file("empty", ""));
    });
    assert!(
        missing.list(&canoa::reach::NoReach).is_err(),
        "an empty token is not sent"
    );
}

fn secure_cluster() -> (KubeStandin, Pki) {
    let pki = Pki::new();
    let cluster = KubeStandin::secure(&pki, false);
    (cluster, pki)
}

#[test]
fn the_api_is_trusted_by_the_authority_the_settings_name_and_by_no_other() {
    let folder = Folder::new("tls");
    let (cluster, pki) = secure_cluster();
    cluster.require_token("secret-token");
    let token = folder.file("token", "secret-token");
    let ca = folder.file("ca.crt", pki.ca_pem());
    let kube = controller(&cluster, |settings| {
        settings.ca_file = Some(ca.clone());
        settings.token_file = Some(token.clone());
    });
    kube.start(start_of(7, Rights::RootAlias), &canoa::reach::NoReach)
        .expect("a start over TLS");
    assert!(
        cluster
            .requests()
            .iter()
            .all(|request| request.authorization.as_deref() == Some("Bearer secret-token"))
    );
    // Without the authority the system's trust does not know this server, and the token is not given to it.
    let strict = controller(&cluster, |settings| {
        settings.token_file = Some(token.clone());
    });
    let before = cluster.requests().len();
    let error = strict
        .list(&canoa::reach::NoReach)
        .expect_err("an untrusted server");
    assert_eq!(code(&error), Code::GUATIAO_ERR_GONE);
    assert_eq!(cluster.requests().len(), before, "no request got through");
    // Another authority does not vouch for it either.
    let other = Pki::new();
    let wrong = controller(&cluster, |settings| {
        settings.ca_file = Some(folder.file("other.crt", other.ca_pem()));
        settings.token_file = Some(token.clone());
    });
    assert!(wrong.list(&canoa::reach::NoReach).is_err());
    assert_eq!(cluster.requests().len(), before);
}

#[test]
fn a_kubeconfig_names_the_cluster_its_authority_and_its_client_certificate() {
    let folder = Folder::new("kubeconfig");
    let pki = Pki::new();
    let cluster = KubeStandin::secure(&pki, true);
    let (chain, key) = pki.client();
    let config = format!(
        "apiVersion: v1\nkind: Config\ncurrent-context: test\nclusters:\n- cluster:\n    certificate-authority-data: {}\n    server: {}\n  name: test\ncontexts:\n- context:\n    cluster: test\n    user: robot\n  name: test\nusers:\n- name: robot\n  user:\n    client-certificate-data: {}\n    client-key-data: {}\n",
        BASE64.encode(pki.ca_pem().as_bytes()),
        cluster.url(),
        BASE64.encode(chain.as_bytes()),
        BASE64.encode(key.as_bytes()),
    );
    let file = folder.file("config", &config);
    let kube = controller(&cluster, |settings| {
        settings.api = None;
        settings.kubeconfig = Some(file.clone());
    });
    kube.start(start_of(7, Rights::RootAlias), &canoa::reach::NoReach)
        .expect("a start with the kubeconfig's certificate");
    assert!(
        cluster
            .requests()
            .iter()
            .all(|request| request.client_certificate && request.authorization.is_none())
    );
    // The same cluster without the client certificate refuses the connection.
    let ca = folder.file("ca.crt", pki.ca_pem());
    let anonymous = controller(&cluster, |settings| settings.ca_file = Some(ca.clone()));
    assert!(anonymous.list(&canoa::reach::NoReach).is_err());
    // A kubeconfig that names a context it lacks says so.
    let missing = controller(&cluster, |settings| {
        settings.api = None;
        settings.kubeconfig = Some(file.clone());
        settings.context = Some(String::from("elsewhere"));
    });
    let error = missing
        .list(&canoa::reach::NoReach)
        .expect_err("no such context");
    assert!(error.to_string().contains("elsewhere"), "{error}");
}

/// Needs a cluster whose nodes run pods in a user namespace and can run the image named by `CANOA_TEST_KUBE_IMAGE` (already on its
/// nodes: the pull is `never`): the kubeconfig in `CANOA_TEST_KUBECONFIG`, and the namespace in `CANOA_TEST_KUBE_NAMESPACE` with a
/// `Role` that grants [`RBAC_RULES`] and no more. Pods, claims and secrets are named for a slot no person has.
#[test]
#[ignore = "needs a Kubernetes cluster: CANOA_TEST_KUBECONFIG, CANOA_TEST_KUBE_NAMESPACE and CANOA_TEST_KUBE_IMAGE"]
fn a_real_cluster_runs_the_instance_and_keeps_the_home() {
    let kubeconfig = std::env::var("CANOA_TEST_KUBECONFIG").expect("a kubeconfig");
    let namespace = std::env::var("CANOA_TEST_KUBE_NAMESPACE").expect("a namespace");
    let image = std::env::var("CANOA_TEST_KUBE_IMAGE").expect("an image");
    let mut settings = KubernetesSettings::new(image);
    settings.kubeconfig = Some(kubeconfig);
    settings.namespace = namespace;
    settings.portal_id = String::from("test");
    settings.pull = String::from("never");
    let kube = Kubernetes::from(settings);
    canoa::instance_controller::contract::check(&kube, 4_000_000, 4_000_000);
}
