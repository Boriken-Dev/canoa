//! The files that run the portal in containers (`packaging/container`: `compose.yaml`, `kubernetes.yaml`, the portal's settings and
//! the image's name service files) say what the controllers expect: the settings are ones the providers accept, the names, ports and
//! labels agree with the code's, and the `Role` grants what `RBAC_RULES` asks and no more.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "tests name what they use from std"
)]

use std::collections::BTreeSet;
use std::path::PathBuf;

use canoa_containers::spec::RUN_DIR;
use canoa_containers::{DockerSettings, KubernetesSettings, RBAC_RULES};
use coqui_acp_api::guatiao::FromValue as _;
use serde_json::Value;

fn folder() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../packaging/container")
}

fn text(path: &str) -> String {
    let file = folder().join(path);
    std::fs::read_to_string(&file).unwrap_or_else(|error| panic!("{}: {error}", file.display()))
}

fn yaml(path: &str) -> Vec<Value> {
    serde_saphyr::from_multiple(&text(path)).unwrap_or_else(|error| panic!("{path}: {error}"))
}

fn toml_of(text: &str) -> Value {
    let table: toml::Table = toml::from_str(text).expect("settings in TOML");
    serde_json::to_value(table).expect("as JSON")
}

fn strings(value: &Value) -> BTreeSet<String> {
    value
        .as_array()
        .expect("a list")
        .iter()
        .map(|item| item.as_str().expect("a string").to_owned())
        .collect()
}

fn document<'a>(documents: &'a [Value], kind: &str, name: &str) -> &'a Value {
    documents
        .iter()
        .find(|item| item["kind"] == kind && item["metadata"]["name"] == name)
        .unwrap_or_else(|| panic!("no {kind} {name}"))
}

fn volume_paths(container: &Value) -> BTreeSet<String> {
    container["volumeMounts"]
        .as_array()
        .expect("mounts")
        .iter()
        .map(|mount| mount["mountPath"].as_str().expect("path").to_owned())
        .collect()
}

/// The group the image gives the portal's account and the proxy joins, with its id.
fn proxy_group() -> (String, String) {
    let line = text("etc/group")
        .lines()
        .find(|line| line.starts_with("canoa-proxy:"))
        .expect("the image's group file names the proxy's group")
        .to_owned();
    let mut fields = line.split(':');
    (
        fields.next().expect("name").to_owned(),
        fields.nth(1).expect("id").to_owned(),
    )
}

#[test]
fn the_composes_portal_settings_are_ones_the_docker_provider_accepts_and_name_what_it_mounts() {
    let config = toml_of(&text("portal/docker.cfg"));
    let settings = &config["portal"]["instances"]["settings"];
    let value = guatiao_serde::from_serde(settings.clone()).expect("a value");
    let parsed = DockerSettings::from_value(&value)
        .expect("DockerSettings takes the file's settings, unknown keys refused");
    assert_eq!(parsed.network, "canoa");
    assert_eq!(config["portal"]["instances"]["controller"], "docker");

    let compose = yaml("compose.yaml").remove(0);
    assert_eq!(
        compose["networks"]["canoa"]["name"], "canoa",
        "the network the settings name"
    );
    let portal = &compose["services"]["portal"];
    let socket = settings["socket"].as_str().expect("socket");
    let mounts: Vec<&str> = portal["volumes"]
        .as_array()
        .expect("volumes")
        .iter()
        .map(|volume| volume.as_str().expect("short form"))
        .collect();
    let mounted = |inside: &str| {
        mounts
            .iter()
            .any(|mount| mount.split(':').any(|part| part == inside))
    };
    assert!(
        mounted(socket),
        "the engine's socket is mounted at {socket}"
    );
    assert!(mounted("/etc/canoa/canoa.cfg"));
    assert!(
        mounted("/var/lib/canoa-portal"),
        "the volume of the portal's database, where its default lies"
    );
    // The people are in the portal's database, which is in that volume unless the file says otherwise.
    if let Some(database) = config["portal"].get("database") {
        assert!(
            database
                .as_str()
                .expect("a path")
                .starts_with("/var/lib/canoa-portal/")
        );
    }
    assert!(
        config["portal"]["instances"]
            .get("identity")
            .is_none_or(|identity| identity.get("ledger").is_none()),
        "the old file of people is not named"
    );
    let socket_dir =
        std::path::Path::new(config["portal"]["socket"].as_str().expect("portal socket"))
            .parent()
            .expect("a folder")
            .to_str()
            .expect("text")
            .to_owned();
    assert!(
        mounted(&socket_dir),
        "the portal's socket folder is shared with the proxy"
    );
    let proxy_mounts: Vec<String> = compose["services"]["proxy"]["volumes"]
        .as_array()
        .expect("volumes")
        .iter()
        .map(|volume| volume.as_str().expect("short form").to_owned())
        .collect();
    assert!(
        proxy_mounts
            .iter()
            .any(|mount| mount.ends_with(&format!(":{socket_dir}")))
    );

    let check = portal["healthcheck"]["test"]
        .as_array()
        .expect("a healthcheck");
    assert_eq!(
        check.last().and_then(Value::as_str),
        config["portal"]["socket"].as_str()
    );

    // The tmpfs the image's name service files are links into is where `canoa container-entry` and portal-entry write.
    assert!(
        portal["tmpfs"]
            .as_array()
            .expect("tmpfs")
            .iter()
            .any(|entry| entry
                .as_str()
                .is_some_and(|entry| entry.starts_with(&format!("{RUN_DIR}:")))),
        "{RUN_DIR} is a tmpfs the portal can write"
    );
    let (group, id) = proxy_group();
    assert_eq!(config["portal"]["socket_group"], group.as_str());
    for service in ["portal", "proxy"] {
        assert!(
            strings(&compose["services"][service]["group_add"]).contains(&id),
            "{service} is in the proxy's group"
        );
    }
    assert_eq!(portal["entrypoint"][0], "/usr/libexec/canoa/portal-entry");
}

#[test]
fn the_kubernetes_manifests_settings_role_and_policy_agree_with_the_controller() {
    let documents = yaml("kubernetes.yaml");
    let map = document(&documents, "ConfigMap", "canoa-portal");
    let config = toml_of(map["data"]["canoa.cfg"].as_str().expect("canoa.cfg"));
    let settings = &config["portal"]["instances"]["settings"];
    let value = guatiao_serde::from_serde(settings.clone()).expect("a value");
    let parsed = KubernetesSettings::from_value(&value)
        .expect("KubernetesSettings takes the manifest's settings");
    assert_eq!(config["portal"]["instances"]["controller"], "kubernetes");
    let defaults = KubernetesSettings::new("x");
    assert_eq!(
        parsed.namespace, defaults.namespace,
        "the namespace the controller makes things in by default"
    );

    // The Role is the controller's calls, in the namespace the settings name, and the service account the portal runs as is bound to it.
    let role = document(&documents, "Role", "canoa-instances");
    assert_eq!(role["metadata"]["namespace"], parsed.namespace.as_str());
    let mut granted: Vec<(String, BTreeSet<String>)> = role["rules"]
        .as_array()
        .expect("rules")
        .iter()
        .map(|rule| {
            assert_eq!(
                rule["apiGroups"],
                serde_json::json!([""]),
                "core resources only"
            );
            let resources = strings(&rule["resources"]);
            assert_eq!(resources.len(), 1, "one resource a rule");
            (
                resources.into_iter().next().expect("one"),
                strings(&rule["verbs"]),
            )
        })
        .collect();
    let mut asked: Vec<(String, BTreeSet<String>)> = RBAC_RULES
        .iter()
        .map(|(resource, verbs)| {
            (
                (*resource).to_owned(),
                verbs.iter().map(|verb| (*verb).to_owned()).collect(),
            )
        })
        .collect();
    granted.sort();
    asked.sort();
    assert_eq!(
        granted, asked,
        "the Role grants what RBAC_RULES asks and no more"
    );

    let binding = document(&documents, "RoleBinding", "canoa-instances");
    assert_eq!(binding["roleRef"]["name"], "canoa-instances");
    let subject = &binding["subjects"][0];
    let deployment = document(&documents, "Deployment", "canoa-portal");
    assert_eq!(
        subject["name"],
        deployment["spec"]["template"]["spec"]["serviceAccountName"]
    );
    assert_eq!(subject["namespace"], deployment["metadata"]["namespace"]);
    document(
        &documents,
        "ServiceAccount",
        subject["name"].as_str().expect("name"),
    );

    // The policy lets the portal's pods reach a person's host on the port the host listens on, and the portal's own label names them.
    let policy = document(&documents, "NetworkPolicy", "canoa-people");
    assert_eq!(policy["metadata"]["namespace"], parsed.namespace.as_str());
    let rule = &policy["spec"]["ingress"][0];
    assert_eq!(rule["ports"][0]["port"].as_u64(), Some(parsed.link_port));
    assert_eq!(
        rule["from"][0]["podSelector"]["matchLabels"]["app"],
        deployment["spec"]["template"]["metadata"]["labels"]["app"]
    );
    assert_eq!(
        rule["from"][0]["namespaceSelector"]["matchLabels"]["kubernetes.io/metadata.name"],
        deployment["metadata"]["namespace"]
    );

    // One image for the portal and for the people, and the same files as the compose file's.
    let portal = &deployment["spec"]["template"]["spec"]["containers"][0];
    assert_eq!(portal["image"], parsed.image.as_str());
    assert_eq!(portal["command"][0], "/usr/libexec/canoa/portal-entry");
    let strip = |text: &str| -> Vec<String> {
        text.lines()
            .map(str::trim)
            .filter(|line| !line.is_empty() && !line.starts_with('#'))
            .map(str::to_owned)
            .collect()
    };
    assert_eq!(
        strip(map["data"]["nginx.conf"].as_str().expect("nginx.conf")),
        strip(&text("portal/nginx.conf")),
        "the proxy's configuration is the compose file's"
    );
    assert_eq!(
        map["data"]["group"].as_str(),
        Some(text("portal/directory/group").as_str())
    );

    // What the portal is given to write and read: its socket's folder is shared with the proxy, and `/run/canoa` is a memory volume.
    let socket = config["portal"]["socket"].as_str().expect("socket");
    let socket_dir = std::path::Path::new(socket)
        .parent()
        .expect("a folder")
        .to_str()
        .expect("text")
        .to_owned();
    let proxy = &deployment["spec"]["template"]["spec"]["containers"][1];
    assert!(volume_paths(portal).contains(&socket_dir));
    assert!(volume_paths(proxy).contains(&socket_dir));
    assert!(volume_paths(portal).contains(RUN_DIR));
    let probe = portal["readinessProbe"]["exec"]["command"]
        .as_array()
        .expect("a probe");
    assert_eq!(probe.last().and_then(Value::as_str), Some(socket));
    let (group, id) = proxy_group();
    assert_eq!(config["portal"]["socket_group"], group.as_str());
    let pod = &deployment["spec"]["template"]["spec"]["securityContext"];
    assert_eq!(pod["fsGroup"].as_u64().map(|id| id.to_string()), Some(id));

    // The person's namespace is one the manifest makes, and the Pod Security level admits root in a user namespace.
    let people = document(&documents, "Namespace", &parsed.namespace);
    assert_eq!(
        people["metadata"]["labels"]["pod-security.kubernetes.io/enforce"],
        "baseline"
    );
}

#[test]
fn the_image_runs_the_portal_as_the_user_the_manifests_name_and_links_the_name_service_files_into_run()
 {
    let containerfile = text("Containerfile");
    for link in ["passwd", "group", "sudoers"] {
        assert!(
            containerfile.contains(&format!("ln -s {RUN_DIR}/etc/{link} /etc/{link}")),
            "/etc/{link} is a link into {RUN_DIR}/etc, where `canoa container-entry` writes it"
        );
    }
    assert!(
        containerfile.contains("--features portal"),
        "the host is built with `canoa portal`"
    );
    assert!(
        containerfile.contains("ENTRYPOINT [\"canoa\"]"),
        "the controllers' instances run `canoa container-entry`"
    );
    let runtime = containerfile
        .split("AS runtime")
        .nth(1)
        .expect("the runtime stage");
    assert!(
        !runtime.lines().any(|line| line.starts_with("USER ")),
        "the controller, compose and the manifest say who runs"
    );
    assert!(
        !runtime.lines().any(|line| line.starts_with("HEALTHCHECK")),
        "it would be asked of every person's host as well"
    );

    let passwd = text("etc/passwd");
    let portal_user = passwd
        .lines()
        .find(|line| line.starts_with("canoa:"))
        .expect("the portal's account");
    assert_eq!(portal_user.split(':').nth(2), Some("10001"));
    let compose = yaml("compose.yaml").remove(0);
    assert_eq!(compose["services"]["portal"]["user"], "10001:10001");
    let documents = yaml("kubernetes.yaml");
    let deployment = document(&documents, "Deployment", "canoa-portal");
    assert_eq!(
        deployment["spec"]["template"]["spec"]["securityContext"]["runAsUser"],
        10001
    );

    let entry = text("portal-entry.sh");
    assert!(entry.contains("exec canoa portal"));
    assert!(entry.contains("/run/canoa/etc"));
    assert!(!entry.contains('\r'), "a shell script is LF");
}
