// typed-boundary: outside-format Kubernetes API
//! What the `kubernetes` controller asks a cluster to make for one person: the pod, the secret that holds the link's key and the claim
//! that holds the home, as JSON. Nothing here talks to a cluster, so every field of a request is checked by comparing JSON.

use alloc::collections::BTreeMap;

use canoa::instance_controller::{Limits, Person, Rights, Storage};
use data_encoding::BASE64;
use serde_json::{Value, json};

use crate::spec::{
    Names, PORTAL_LABEL, RUN_DIR, SLOT_LABEL, STORAGE_LABEL, capabilities_of, environment_of,
    host_command, inner_id, privileges_gained,
};

/// The annotation with the person's key. A label's value cannot hold the `:` of a key, an annotation's can.
pub const PERSON_ANNOTATION: &str = "canoa.dev/person";
/// The annotation with the person's sign-in name.
pub const NAME_ANNOTATION: &str = "canoa.dev/name";

/// The folder the link's key is mounted at, and the file in it the host reads.
pub const KEY_DIR: &str = "/run/canoa/link";
/// The name of the key's file in [`KEY_DIR`].
pub const KEY_ITEM: &str = "key";

/// The size of a person's claim when neither the start nor the settings say.
pub const DEFAULT_CLAIM_BYTES: u64 = 5 << 30;

/// How the kubelet is told to pull the image.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PullPolicy {
    /// Never: the image is on the node already.
    Never,
    /// Only when the node lacks it.
    IfNotPresent,
    /// Every start.
    Always,
}

impl PullPolicy {
    const fn name(self) -> &'static str {
        match self {
            Self::Never => "Never",
            Self::IfNotPresent => "IfNotPresent",
            Self::Always => "Always",
        }
    }
}

/// Everything the pod, the secret and the claim are made from.
#[derive(Clone, Debug)]
pub struct PodSpec<'a> {
    /// The image.
    pub image: &'a str,
    /// What the kubelet does about the image.
    pub pull: PullPolicy,
    /// The portal's id.
    pub portal: &'a str,
    /// Whose instance.
    pub person: &'a Person,
    /// Where their home is.
    pub storage: Storage,
    /// The size of the claim, or of an instance store.
    pub storage_bytes: Option<u64>,
    /// An instance store in memory, not on the node's disk.
    pub instance_memory: bool,
    /// What the instance may use.
    pub limits: Limits,
    /// Seconds idle before the host ends itself.
    pub idle_seconds: u64,
    /// The host's port.
    pub link_port: u16,
    /// A secret the kubelet pulls the image with.
    pub pull_secret: Option<&'a str>,
    /// The claim's storage class; the cluster's default when `None`.
    pub storage_class: Option<&'a str>,
    /// The runtime class of the pod.
    pub runtime_class: Option<&'a str>,
    /// The labels a node must have.
    pub node_selector: &'a [(String, String)],
    /// The taints the pod tolerates, as the API writes them.
    pub tolerations: &'a [Value],
    /// Labels the operator adds.
    pub labels: &'a [(String, String)],
}

impl PodSpec<'_> {
    fn names(&self) -> Names {
        Names::new(self.portal, self.person.slot)
    }

    /// The labels of everything made here: the operator's first, so that none of them can take a label of ours.
    #[must_use]
    pub fn labels(&self) -> BTreeMap<String, String> {
        let mut labels: BTreeMap<String, String> = self.labels.iter().cloned().collect();
        labels.insert(PORTAL_LABEL.to_owned(), self.portal.to_owned());
        labels.insert(SLOT_LABEL.to_owned(), self.person.slot.to_string());
        labels.insert(
            STORAGE_LABEL.to_owned(),
            match self.storage {
                Storage::Instance => "instance",
                _ => "persistent",
            }
            .to_owned(),
        );
        labels
    }

    fn annotations(&self) -> Value {
        json!({
            PERSON_ANNOTATION: self.person.key,
            NAME_ANNOTATION: self.person.name,
        })
    }

    fn metadata(&self, name: &str) -> Value {
        json!({"name": name, "labels": self.labels(), "annotations": self.annotations()})
    }

    /// The secret that holds the link's key: a file the host reads, in no environment variable and no argument.
    #[must_use]
    pub fn secret(&self, key_hex: &str) -> Value {
        json!({
            "apiVersion": "v1",
            "kind": "Secret",
            "metadata": self.metadata(&self.names().secret()),
            "type": "Opaque",
            "data": {KEY_ITEM: BASE64.encode(key_hex.as_bytes())},
        })
    }

    /// The claim that holds the person's home.
    #[must_use]
    pub fn claim(&self) -> Value {
        let mut spec = json!({
            "accessModes": ["ReadWriteOnce"],
            "resources": {"requests": {"storage": self.storage_bytes.unwrap_or(DEFAULT_CLAIM_BYTES).to_string()}},
        });
        if let Some(class) = self.storage_class {
            spec["storageClassName"] = json!(class);
        }
        json!({
            "apiVersion": "v1",
            "kind": "PersistentVolumeClaim",
            "metadata": self.metadata(&self.names().volume()),
            "spec": spec,
        })
    }

    fn home_volume(&self) -> Value {
        match (self.storage, self.instance_memory) {
            (Storage::Instance, true) => {
                let mut empty = json!({"medium": "Memory"});
                if let Some(bytes) = self.storage_bytes {
                    empty["sizeLimit"] = json!(bytes.to_string());
                }
                json!({"name": "home", "emptyDir": empty})
            }
            (Storage::Instance, false) => {
                let mut empty = json!({});
                if let Some(bytes) = self.storage_bytes {
                    empty["sizeLimit"] = json!(bytes.to_string());
                }
                json!({"name": "home", "emptyDir": empty})
            }
            _ => json!({
                "name": "home",
                "persistentVolumeClaim": {"claimName": self.names().volume()},
            }),
        }
    }

    /// The pod: a bare pod, since the portal is the controller; `hostUsers: false`, so that root inside is no id of the node's.
    #[must_use]
    pub fn pod(&self) -> Value {
        let person = self.person;
        let sudo = matches!(person.rights, Rights::Sudo);
        let mut limits = serde_json::Map::new();
        if let Some(millis) = self.limits.cpu_millis {
            limits.insert("cpu".into(), json!(format!("{millis}m")));
        }
        if let Some(bytes) = self.limits.memory_bytes {
            limits.insert("memory".into(), json!(bytes.to_string()));
        }
        let mut capabilities = json!({"drop": ["ALL"]});
        let add = capabilities_of(person.rights);
        if !add.is_empty() {
            capabilities["add"] = json!(add);
        }
        let mut pod_security = json!({"seccompProfile": {"type": "RuntimeDefault"}});
        if sudo {
            // The key's file is group-readable by the person's own group, which is all the host that has become them can use.
            pod_security["fsGroup"] = json!(inner_id(person.rights));
        }
        let environment: Vec<Value> = environment_of(person)
            .into_iter()
            .map(|(name, value)| json!({"name": name, "value": value}))
            .collect();
        let mut spec = json!({
            "hostUsers": false,
            "restartPolicy": "OnFailure",
            "automountServiceAccountToken": false,
            "enableServiceLinks": false,
            "securityContext": pod_security,
            "containers": [{
                "name": "host",
                "image": self.image,
                "imagePullPolicy": self.pull.name(),
                "args": host_command(
                    &person.name,
                    self.link_port,
                    self.idle_seconds,
                    Some(&format!("{KEY_DIR}/{KEY_ITEM}")),
                ),
                "env": environment,
                "ports": [{"name": "link", "containerPort": self.link_port, "protocol": "TCP"}],
                "securityContext": {
                    "privileged": false,
                    "runAsUser": 0,
                    "runAsGroup": 0,
                    "runAsNonRoot": false,
                    "allowPrivilegeEscalation": privileges_gained(person.rights),
                    "readOnlyRootFilesystem": true,
                    "capabilities": capabilities,
                },
                "resources": {"limits": limits},
                "volumeMounts": [
                    {"name": "home", "mountPath": format!("/home/{}", person.name)},
                    {"name": "run", "mountPath": RUN_DIR},
                    {"name": "tmp", "mountPath": "/tmp"},
                    {"name": "link", "mountPath": KEY_DIR, "readOnly": true},
                ],
            }],
            "volumes": [
                self.home_volume(),
                {"name": "run", "emptyDir": {"medium": "Memory"}},
                {"name": "tmp", "emptyDir": {"medium": "Memory"}},
                {"name": "link", "secret": {
                    "secretName": self.names().secret(),
                    // Read by the person's own id: 0400, or 0440 for the group of a person who has become 1000.
                    "defaultMode": if sudo { 0o440 } else { 0o400 },
                    "items": [{"key": KEY_ITEM, "path": KEY_ITEM}],
                }},
            ],
        });
        if let Some(class) = self.runtime_class {
            spec["runtimeClassName"] = json!(class);
        }
        if !self.node_selector.is_empty() {
            let selector: BTreeMap<&str, &str> = self
                .node_selector
                .iter()
                .map(|(key, value)| (key.as_str(), value.as_str()))
                .collect();
            spec["nodeSelector"] = json!(selector);
        }
        if !self.tolerations.is_empty() {
            spec["tolerations"] = json!(self.tolerations);
        }
        if let Some(secret) = self.pull_secret {
            spec["imagePullSecrets"] = json!([{"name": secret}]);
        }
        json!({
            "apiVersion": "v1",
            "kind": "Pod",
            "metadata": self.metadata(&self.names().container()),
            "spec": spec,
        })
    }
}

/// A taint a pod tolerates, from `KEY=VALUE:EFFECT` (the taint with that value) or `KEY:EFFECT` (any value).
///
/// # Errors
///
/// Why the text is neither.
pub fn toleration(text: &str) -> Result<Value, String> {
    let (taint, effect) = text
        .rsplit_once(':')
        .ok_or_else(|| format!("`{text}` is not KEY=VALUE:EFFECT or KEY:EFFECT"))?;
    if !matches!(effect, "NoSchedule" | "PreferNoSchedule" | "NoExecute") {
        return Err(format!(
            "`{text}`: the effect is NoSchedule, PreferNoSchedule or NoExecute"
        ));
    }
    match taint.split_once('=') {
        Some((key, value)) if !key.is_empty() => {
            Ok(json!({"key": key, "operator": "Equal", "value": value, "effect": effect}))
        }
        None if !taint.is_empty() => {
            Ok(json!({"key": taint, "operator": "Exists", "effect": effect}))
        }
        _ => Err(format!("`{text}` names no taint")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn person(rights: Rights) -> Person {
        let mut person = Person::new("uid:1001", "ana", 7);
        person.rights = rights;
        person
    }

    fn spec<'a>(person: &'a Person) -> PodSpec<'a> {
        PodSpec {
            image: "registry.example/canoa@sha256:00",
            pull: PullPolicy::IfNotPresent,
            portal: "default",
            person,
            storage: Storage::Persistent,
            storage_bytes: None,
            instance_memory: false,
            limits: Limits::default(),
            idle_seconds: 1800,
            link_port: 7870,
            pull_secret: None,
            storage_class: None,
            runtime_class: None,
            node_selector: &[],
            tolerations: &[],
            labels: &[],
        }
    }

    #[test]
    fn a_person_is_a_bare_hardened_pod_with_a_root_the_cluster_maps() {
        let person = person(Rights::RootAlias);
        let body = spec(&person).pod();
        let pod = &body["spec"];
        assert_eq!(pod["hostUsers"], json!(false));
        assert_eq!(pod["restartPolicy"], "OnFailure");
        assert_eq!(pod["automountServiceAccountToken"], json!(false));
        assert_eq!(pod["enableServiceLinks"], json!(false));
        for host in ["hostNetwork", "hostPID", "hostIPC"] {
            assert!(pod.get(host).is_none(), "{host}");
        }
        let container = &pod["containers"][0];
        assert_eq!(
            container["securityContext"]["readOnlyRootFilesystem"],
            json!(true)
        );
        assert_eq!(
            container["securityContext"]["allowPrivilegeEscalation"],
            json!(false)
        );
        assert_eq!(
            container["securityContext"]["capabilities"],
            json!({"drop": ["ALL"]})
        );
        assert_eq!(
            container["env"],
            json!([
                {"name": "CANOA_RIGHTS", "value": "root-alias"},
                {"name": "CANOA_USER", "value": "ana"},
            ])
        );
        assert_eq!(body["metadata"]["name"], "canoa-p7");
        assert_eq!(
            body["metadata"]["annotations"][PERSON_ANNOTATION],
            "uid:1001"
        );
        assert_eq!(body["metadata"]["labels"][SLOT_LABEL], "7");
        assert_eq!(
            pod["volumes"][0],
            json!({"name": "home", "persistentVolumeClaim": {"claimName": "canoa-home-7"}})
        );
    }

    #[test]
    fn the_key_is_a_mounted_file_and_in_no_pod_field() {
        let person = person(Rights::RootAlias);
        let spec = spec(&person);
        let body = spec.pod().to_string();
        let key = "ab".repeat(32);
        assert!(!body.contains(&key));
        assert!(body.contains("--portal-link-key"));
        assert!(body.contains("/run/canoa/link/key"));
        let secret = spec.secret(&key);
        assert_eq!(secret["metadata"]["name"], "canoa-link-7");
        assert_eq!(secret["data"]["key"], BASE64.encode(key.as_bytes()));
        assert_eq!(
            spec.pod()["spec"]["volumes"][3]["secret"]["defaultMode"],
            0o400
        );
    }

    #[test]
    fn a_person_with_sudo_gets_what_becoming_them_needs_and_a_key_their_group_reads() {
        let person = person(Rights::Sudo);
        let body = spec(&person).pod();
        let container = &body["spec"]["containers"][0]["securityContext"];
        assert_eq!(container["allowPrivilegeEscalation"], json!(true));
        assert_eq!(
            container["capabilities"]["add"],
            json!([
                "CHOWN",
                "DAC_OVERRIDE",
                "FOWNER",
                "SETUID",
                "SETGID",
                "AUDIT_WRITE"
            ])
        );
        assert_eq!(body["spec"]["securityContext"]["fsGroup"], 1000);
        assert_eq!(body["spec"]["volumes"][3]["secret"]["defaultMode"], 0o440);
    }

    #[test]
    fn limits_storage_and_scheduling_become_the_clusters_words() {
        let person = person(Rights::RootAlias);
        let nodes = [(String::from("pool"), String::from("people"))];
        let taints = [toleration("dedicated=canoa:NoSchedule").expect("a toleration")];
        let mut spec = spec(&person);
        spec.limits.cpu_millis = Some(2000);
        spec.limits.memory_bytes = Some(2 << 30);
        spec.runtime_class = Some("gvisor");
        spec.node_selector = &nodes;
        spec.tolerations = &taints;
        spec.pull_secret = Some("registry");
        spec.pull = PullPolicy::Never;
        let body = spec.pod();
        let pod = &body["spec"];
        assert_eq!(
            pod["containers"][0]["resources"],
            json!({"limits": {"cpu": "2000m", "memory": "2147483648"}})
        );
        assert_eq!(pod["runtimeClassName"], "gvisor");
        assert_eq!(pod["nodeSelector"], json!({"pool": "people"}));
        assert_eq!(pod["tolerations"][0]["operator"], "Equal");
        assert_eq!(pod["imagePullSecrets"], json!([{"name": "registry"}]));
        assert_eq!(pod["containers"][0]["imagePullPolicy"], "Never");

        spec.storage_class = Some("fast");
        spec.storage_bytes = Some(1 << 30);
        let claim = spec.claim();
        assert_eq!(claim["spec"]["storageClassName"], "fast");
        assert_eq!(
            claim["spec"]["resources"]["requests"]["storage"],
            "1073741824"
        );
        assert_eq!(claim["spec"]["accessModes"], json!(["ReadWriteOnce"]));
    }

    #[test]
    fn an_instance_store_is_an_empty_dir_that_may_live_in_memory() {
        let person = person(Rights::RootAlias);
        let mut spec = spec(&person);
        spec.storage = Storage::Instance;
        spec.storage_bytes = Some(1 << 30);
        assert_eq!(
            spec.pod()["spec"]["volumes"][0],
            json!({"name": "home", "emptyDir": {"sizeLimit": "1073741824"}})
        );
        assert_eq!(spec.pod()["metadata"]["labels"][STORAGE_LABEL], "instance");
        spec.instance_memory = true;
        assert_eq!(
            spec.pod()["spec"]["volumes"][0]["emptyDir"]["medium"],
            "Memory"
        );
    }

    #[test]
    fn the_operators_labels_cannot_take_one_of_ours() {
        let person = person(Rights::RootAlias);
        let extra = [
            (PORTAL_LABEL.to_owned(), "other".to_owned()),
            ("team".to_owned(), "red".to_owned()),
        ];
        let mut spec = spec(&person);
        spec.labels = &extra;
        let labels = spec.labels();
        assert_eq!(labels[PORTAL_LABEL], "default");
        assert_eq!(labels["team"], "red");
    }

    #[test]
    fn a_toleration_is_a_taint_and_an_effect() {
        assert_eq!(
            toleration("gpu:NoExecute"),
            Ok(json!({"key": "gpu", "operator": "Exists", "effect": "NoExecute"}))
        );
        for bad in ["gpu", "gpu:Sometimes", ":NoSchedule", "=x:NoSchedule"] {
            assert!(toleration(bad).is_err(), "{bad}");
        }
    }
}
