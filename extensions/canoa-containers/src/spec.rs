//! What the controller asks an engine to make for one person: the names, the labels, the command, and the two forms of the create
//! request (Docker's, which Podman answers too, and Podman's own, which alone can map a person's ids). Nothing here talks to an
//! engine, so every field of a request is checked by comparing JSON.

use alloc::collections::BTreeMap;
use std::io::Read as _;

use canoa::instance_controller::{Limits, Person, Rights, Storage};
use serde_json::{Value, json};

/// The label every instance and volume this controller makes carries, with the id of the portal that made it.
pub const PORTAL_LABEL: &str = "canoa.dev/portal";
/// The label with the person's key.
pub const PERSON_LABEL: &str = "canoa.dev/person";
/// The label with the person's sign-in name.
pub const NAME_LABEL: &str = "canoa.dev/name";
/// The label with the person's slot.
pub const SLOT_LABEL: &str = "canoa.dev/slot";
/// The label with the storage mode the instance was made with.
pub const STORAGE_LABEL: &str = "canoa.dev/storage";

/// The folder the host's sockets and the link's key live in, a tmpfs.
pub const RUN_DIR: &str = "/run/canoa";
/// The name of the file the link's key is in, under [`RUN_DIR`].
pub const KEY_FILE: &str = "link.key";

/// The capabilities a person with `sudo` needs on top of none: `container-entry` makes files for the person and becomes them, and
/// `sudo` then does what root does.
const SUDO_CAPS: [&str; 6] = [
    "CHOWN",
    "DAC_OVERRIDE",
    "FOWNER",
    "SETUID",
    "SETGID",
    "AUDIT_WRITE",
];

/// The id the host runs as inside: root for a person who is root's alias, 1000 for one with `sudo`.
#[must_use]
pub const fn inner_id(rights: Rights) -> u32 {
    match rights {
        Rights::Sudo => 1000,
        _ => 0,
    }
}

/// The arguments of the image's `canoa` that make `name`'s host: `container-entry` makes the person and becomes it. `key_file` is
/// where the host reads the link's key when that is not the default.
#[must_use]
pub fn host_command(
    name: &str,
    link_port: u16,
    idle_seconds: u64,
    key_file: Option<&str>,
) -> Vec<String> {
    let mut command: Vec<String> = [
        "container-entry",
        "--",
        "serve",
        "--portal",
        &format!("{RUN_DIR}/{name}"),
        "--portal-user",
        name,
        "--portal-namespace",
        "--portal-link",
        &format!("tcp:{link_port}"),
    ]
    .map(str::to_owned)
    .to_vec();
    if let Some(file) = key_file {
        command.push(String::from("--portal-link-key"));
        command.push(file.to_owned());
    }
    command.extend(
        [
            "--portal-idle",
            &idle_seconds.max(1).to_string(),
            "--supervised",
        ]
        .map(str::to_owned),
    );
    command
}

/// The environment `container-entry` reads. The key of the link is never in it.
#[must_use]
pub fn environment_of(person: &Person) -> BTreeMap<String, String> {
    BTreeMap::from([
        ("CANOA_USER".to_owned(), person.name.clone()),
        (
            "CANOA_RIGHTS".to_owned(),
            match person.rights {
                Rights::Sudo => "sudo",
                _ => "root-alias",
            }
            .to_owned(),
        ),
    ])
}

/// The capabilities an instance keeps: none, but what a person with `sudo` needs.
#[must_use]
pub fn capabilities_of(rights: Rights) -> Vec<&'static str> {
    match rights {
        Rights::Sudo => SUDO_CAPS.to_vec(),
        _ => Vec::new(),
    }
}

/// Whether an instance may gain privileges (the opposite of `no-new-privileges`): only a person with `sudo`.
#[must_use]
pub const fn privileges_gained(rights: Rights) -> bool {
    matches!(rights, Rights::Sudo)
}

/// Whether `name` is one a person's container can carry: it goes into a command, an environment variable and a path.
#[must_use]
pub fn valid_name(name: &str) -> bool {
    let mut chars = name.chars();
    chars
        .next()
        .is_some_and(|first| first.is_ascii_alphabetic() || first == '_')
        && name.len() <= 32
        && chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-'))
}

/// Whether `id` can sit in the name of a container and in a label: letters, digits, `_`, `.` and `-`, at most 32.
#[must_use]
pub fn valid_portal_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 32
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-'))
}

/// The names an engine knows one person's things by. They come from the slot, never from the sign-in's name, so that a reused name
/// never reaches a former person's volume.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Names {
    portal: String,
    slot: u32,
}

impl Names {
    /// The names of the portal `portal`'s person in `slot`.
    #[must_use]
    pub fn new(portal: &str, slot: u32) -> Self {
        Self {
            portal: portal.to_owned(),
            slot,
        }
    }

    fn infix(&self) -> String {
        if self.portal == "default" {
            String::new()
        } else {
            format!("{}-", self.portal)
        }
    }

    /// The container's name; also its address on a network of its own.
    #[must_use]
    pub fn container(&self) -> String {
        format!("canoa-{}p{}", self.infix(), self.slot)
    }

    /// The volume that holds the person's home.
    #[must_use]
    pub fn volume(&self) -> String {
        format!("canoa-{}home-{}", self.infix(), self.slot)
    }

    /// The cluster's secret that holds the link's key.
    #[must_use]
    pub fn secret(&self) -> String {
        format!("canoa-{}link-{}", self.infix(), self.slot)
    }
}

/// The ids a Podman create maps, as it takes them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Mapping {
    /// The first id outside, in the namespace the engine runs in.
    pub host_start: u64,
    /// How many ids.
    pub size: u32,
}

/// Everything one create request is made from.
#[derive(Clone, Debug)]
pub struct Spec<'a> {
    /// The image.
    pub image: &'a str,
    /// The portal's id.
    pub portal: &'a str,
    /// Whose instance.
    pub person: &'a Person,
    /// Where their home is.
    pub storage: Storage,
    /// How large an instance store in memory is.
    pub storage_bytes: Option<u64>,
    /// An instance store in memory, not on disk.
    pub instance_memory: bool,
    /// What the instance may use.
    pub limits: Limits,
    /// Seconds idle before the host ends itself.
    pub idle_seconds: u64,
    /// The host's port.
    pub link_port: u16,
    /// The network the portal and the instances share, or empty to publish the port on loopback.
    pub network: &'a str,
    /// The cgroup the instance's own sit under.
    pub parent: Option<&'a str>,
    /// The OCI runtime.
    pub runtime: Option<&'a str>,
    /// Labels the operator adds.
    pub labels: &'a [(String, String)],
    /// The ids to map, for an engine that maps them for one container.
    pub mapping: Option<Mapping>,
}

impl Spec<'_> {
    fn names(&self) -> Names {
        Names::new(self.portal, self.person.slot)
    }

    /// The home folder inside.
    fn home(&self) -> String {
        format!("/home/{}", self.person.name)
    }

    /// The labels of the container and the volume: the operator's first, so that none of them can take a label of ours.
    #[must_use]
    pub fn labels(&self) -> BTreeMap<String, String> {
        let mut labels: BTreeMap<String, String> = self.labels.iter().cloned().collect();
        labels.insert(PORTAL_LABEL.to_owned(), self.portal.to_owned());
        labels.insert(PERSON_LABEL.to_owned(), self.person.key.clone());
        labels.insert(NAME_LABEL.to_owned(), self.person.name.clone());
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

    /// The command: the image's `canoa` runs `container-entry`, which makes the person and becomes the host.
    #[must_use]
    pub fn command(&self) -> Vec<String> {
        host_command(&self.person.name, self.link_port, self.idle_seconds, None)
    }

    /// The environment `container-entry` reads. The key of the link is never in it.
    #[must_use]
    pub fn environment(&self) -> BTreeMap<String, String> {
        environment_of(self.person)
    }

    fn capabilities(&self) -> Vec<&'static str> {
        capabilities_of(self.person.rights)
    }

    /// Whether the instance may gain privileges: only a person with `sudo`.
    fn no_new_privileges(&self) -> bool {
        !privileges_gained(self.person.rights)
    }

    fn nano_cpus(&self) -> Option<i64> {
        self.limits
            .cpu_millis
            .map(|millis| i64::from(millis) * 1_000_000)
    }

    fn port_key(&self) -> String {
        format!("{}/tcp", self.link_port)
    }

    /// The request that creates the container, in the form Docker's API takes (and Podman's compatible one).
    #[must_use]
    pub fn compat_create(&self) -> Value {
        let home = self.home();
        let mut mounts = Vec::new();
        match (self.storage, self.instance_memory) {
            (Storage::Instance, true) => {
                let mut tmpfs = json!({"Mode": 0o700});
                if let Some(bytes) = self.storage_bytes {
                    tmpfs["SizeBytes"] = json!(bytes);
                }
                mounts.push(json!({"Type": "tmpfs", "Target": home, "TmpfsOptions": tmpfs}));
            }
            (Storage::Instance, false) => {
                mounts.push(json!({"Type": "volume", "Target": home}));
            }
            _ => mounts.push(json!({
                "Type": "volume",
                "Source": self.names().volume(),
                "Target": home,
                "VolumeOptions": {"Labels": self.labels()},
            })),
        }
        let mut host = json!({
            "Mounts": mounts,
            "Tmpfs": {
                RUN_DIR: "rw,nosuid,nodev,mode=0755",
                "/tmp": "rw,nosuid,nodev,mode=1777",
            },
            "ReadonlyRootfs": true,
            "CapDrop": ["ALL"],
            "CapAdd": self.capabilities(),
            "SecurityOpt": if self.no_new_privileges() { vec!["no-new-privileges"] } else { Vec::new() },
            "RestartPolicy": {"Name": "on-failure", "MaximumRetryCount": 0},
            "NetworkMode": if self.network.is_empty() { "bridge" } else { self.network },
        });
        if self.network.is_empty() {
            host["PortBindings"] =
                json!({ self.port_key(): [{"HostIp": "127.0.0.1", "HostPort": ""}] });
        }
        if let Some(bytes) = self.limits.memory_bytes {
            host["Memory"] = json!(bytes);
        }
        if let Some(nano) = self.nano_cpus() {
            host["NanoCpus"] = json!(nano);
        }
        if let Some(pids) = self.limits.pids {
            host["PidsLimit"] = json!(pids);
        }
        if let Some(parent) = self.parent {
            host["CgroupParent"] = json!(parent);
        }
        if let Some(runtime) = self.runtime {
            host["Runtime"] = json!(runtime);
        }
        json!({
            "Image": self.image,
            "Hostname": self.person.name,
            "User": "0:0",
            "Cmd": self.command(),
            "Env": self.environment().iter().map(|(key, value)| format!("{key}={value}")).collect::<Vec<_>>(),
            "Labels": self.labels(),
            "ExposedPorts": { self.port_key(): {} },
            "HostConfig": host,
        })
    }

    /// The request that creates the container in Podman's own form (`/libpod/containers/create`), which alone takes the ids to map.
    #[must_use]
    pub fn libpod_create(&self) -> Value {
        let home = self.home();
        let mut mounts = vec![
            json!({"destination": RUN_DIR, "type": "tmpfs", "source": "tmpfs", "options": ["rw", "nosuid", "nodev", "mode=0755"]}),
            json!({"destination": "/tmp", "type": "tmpfs", "source": "tmpfs", "options": ["rw", "nosuid", "nodev", "mode=1777"]}),
        ];
        let mut volumes = Vec::new();
        match (self.storage, self.instance_memory) {
            (Storage::Instance, true) => {
                let mut options = vec![String::from("rw"), String::from("mode=0700")];
                if let Some(bytes) = self.storage_bytes {
                    options.push(format!("size={bytes}"));
                }
                mounts.push(
                    json!({"destination": home, "type": "tmpfs", "source": "tmpfs", "options": options}),
                );
            }
            (Storage::Instance, false) => {
                volumes.push(json!({"Dest": home, "IsAnonymous": true}));
            }
            _ => volumes.push(json!({"Name": self.names().volume(), "Dest": home})),
        }
        let mut body = json!({
            "name": self.names().container(),
            "image": self.image,
            "hostname": self.person.name,
            "user": "0:0",
            "command": self.command(),
            "env": self.environment(),
            "labels": self.labels(),
            "mounts": mounts,
            "volumes": volumes,
            "read_only_filesystem": true,
            "cap_drop": ["ALL"],
            "cap_add": self.capabilities(),
            "no_new_privileges": self.no_new_privileges(),
            "restart_policy": "on-failure",
            "restart_tries": 0,
            "userns": {"nsmode": "private"},
        });
        if self.network.is_empty() {
            body["netns"] = json!({"nsmode": "bridge"});
            body["portmappings"] = json!([{
                "container_port": self.link_port,
                "host_ip": "127.0.0.1",
                "host_port": 0,
                "protocol": "tcp",
            }]);
        } else {
            body["netns"] = json!({"nsmode": "bridge"});
            body["Networks"] = json!({ self.network: {} });
        }
        if let Some(mapping) = self.mapping {
            let each =
                json!([{"container_id": 0, "host_id": mapping.host_start, "size": mapping.size}]);
            body["idmappings"] = json!({
                "HostUIDMapping": false,
                "HostGIDMapping": false,
                "UIDMap": each,
                "GIDMap": each,
            });
        }
        let mut limits = serde_json::Map::new();
        if let Some(bytes) = self.limits.memory_bytes {
            limits.insert("memory".into(), json!({"limit": bytes}));
        }
        if let Some(millis) = self.limits.cpu_millis {
            limits.insert(
                "cpu".into(),
                json!({"quota": i64::from(millis) * 100, "period": 100_000}),
            );
        }
        if let Some(pids) = self.limits.pids {
            limits.insert("pids".into(), json!({"limit": pids}));
        }
        if !limits.is_empty() {
            body["resource_limits"] = Value::Object(limits);
        }
        if let Some(parent) = self.parent {
            body["cgroup_parent"] = json!(parent);
        }
        if let Some(runtime) = self.runtime {
            body["oci_runtime"] = json!(runtime);
        }
        body
    }
}

/// The tar archive that puts the link's key at [`RUN_DIR`]`/`[`KEY_FILE`], readable by the person alone.
///
/// # Errors
///
/// When the archive cannot be built, which for one small file it never is.
pub fn key_archive(key_hex: &str, owner: u32) -> std::io::Result<Vec<u8>> {
    let mut builder = tar::Builder::new(Vec::new());
    let mut header = tar::Header::new_ustar();
    header.set_size(key_hex.len() as u64);
    header.set_mode(0o400);
    header.set_uid(u64::from(owner));
    header.set_gid(u64::from(owner));
    header.set_mtime(0);
    header.set_entry_type(tar::EntryType::Regular);
    builder.append_data(&mut header, KEY_FILE, key_hex.as_bytes())?;
    builder.into_inner()
}

/// The text of the first file of a tar archive, which is what the engine answers a read of the key's file with.
#[must_use]
pub fn first_file(archive: &[u8]) -> Option<String> {
    let mut archive = tar::Archive::new(archive);
    let mut entry = archive.entries().ok()?.next()?.ok()?;
    let mut text = String::new();
    entry.read_to_string(&mut text).ok()?;
    Some(text.trim().to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn person(rights: Rights) -> Person {
        let mut person = Person::new("uid:1001", "ana", 7);
        person.rights = rights;
        person
    }

    fn spec<'a>(person: &'a Person, labels: &'a [(String, String)]) -> Spec<'a> {
        Spec {
            image: "registry.example/canoa@sha256:00",
            portal: "default",
            person,
            storage: Storage::Persistent,
            storage_bytes: None,
            instance_memory: false,
            limits: Limits::default(),
            idle_seconds: 1800,
            link_port: 7870,
            network: "canoa",
            parent: None,
            runtime: None,
            labels,
            mapping: None,
        }
    }

    #[test]
    fn names_come_from_the_slot_and_a_second_portal_has_names_of_its_own() {
        assert_eq!(Names::new("default", 7).container(), "canoa-p7");
        assert_eq!(Names::new("default", 7).volume(), "canoa-home-7");
        assert_eq!(Names::new("lab", 7).container(), "canoa-lab-p7");
        assert_eq!(Names::new("lab", 7).volume(), "canoa-lab-home-7");
    }

    #[test]
    fn the_operators_labels_cannot_take_one_of_ours() {
        let person = person(Rights::RootAlias);
        let extra = vec![
            (PORTAL_LABEL.to_owned(), "other".to_owned()),
            ("team".to_owned(), "red".to_owned()),
        ];
        let labels = spec(&person, &extra).labels();
        assert_eq!(labels[PORTAL_LABEL], "default");
        assert_eq!(labels["team"], "red");
        assert_eq!(labels[SLOT_LABEL], "7");
    }

    #[test]
    fn the_command_runs_the_host_for_the_person_and_the_key_is_not_in_it() {
        let person = person(Rights::RootAlias);
        let spec = spec(&person, &[]);
        let command = spec.command().join(" ");
        assert_eq!(
            command,
            "container-entry -- serve --portal /run/canoa/ana --portal-user ana --portal-namespace --portal-link tcp:7870 --portal-idle 1800 --supervised"
        );
        assert!(!spec.compat_create().to_string().contains("link.key"));
    }

    #[test]
    fn a_root_alias_instance_drops_every_capability_and_keeps_no_new_privileges() {
        let person = person(Rights::RootAlias);
        let body = spec(&person, &[]).compat_create();
        let host = &body["HostConfig"];
        assert_eq!(host["CapDrop"], json!(["ALL"]));
        assert_eq!(host["CapAdd"], json!([]));
        assert_eq!(host["SecurityOpt"], json!(["no-new-privileges"]));
        assert_eq!(host["ReadonlyRootfs"], json!(true));
        assert_eq!(
            body["Env"],
            json!(["CANOA_RIGHTS=root-alias", "CANOA_USER=ana"])
        );
    }

    #[test]
    fn a_sudo_instance_gets_what_becoming_the_person_needs_and_no_more() {
        let person = person(Rights::Sudo);
        let body = spec(&person, &[]).compat_create();
        let host = &body["HostConfig"];
        assert_eq!(host["CapDrop"], json!(["ALL"]));
        assert_eq!(
            host["CapAdd"],
            json!([
                "CHOWN",
                "DAC_OVERRIDE",
                "FOWNER",
                "SETUID",
                "SETGID",
                "AUDIT_WRITE"
            ])
        );
        assert_eq!(host["SecurityOpt"], json!([]));
    }

    #[test]
    fn persistent_storage_is_the_volume_of_the_slot_and_an_instance_store_is_anonymous_or_memory() {
        let person = person(Rights::RootAlias);
        let mut spec = spec(&person, &[]);
        let mount = &spec.compat_create()["HostConfig"]["Mounts"][0];
        assert_eq!(mount["Source"], "canoa-home-7");
        assert_eq!(mount["Target"], "/home/ana");
        spec.storage = Storage::Instance;
        let mount = &spec.compat_create()["HostConfig"]["Mounts"][0];
        assert_eq!(*mount, json!({"Type": "volume", "Target": "/home/ana"}));
        spec.instance_memory = true;
        spec.storage_bytes = Some(1 << 30);
        let mount = &spec.compat_create()["HostConfig"]["Mounts"][0];
        assert_eq!(mount["Type"], "tmpfs");
        assert_eq!(mount["TmpfsOptions"]["SizeBytes"], json!(1_u64 << 30));
    }

    #[test]
    fn limits_and_a_network_become_the_engines_words() {
        let person = person(Rights::RootAlias);
        let mut spec = spec(&person, &[]);
        spec.limits.cpu_millis = Some(2000);
        spec.limits.memory_bytes = Some(2 << 30);
        spec.limits.pids = Some(512);
        spec.parent = Some("canoa.slice");
        let host = spec.compat_create()["HostConfig"].clone();
        assert_eq!(host["NanoCpus"], json!(2_000_000_000_i64));
        assert_eq!(host["Memory"], json!(2_u64 << 30));
        assert_eq!(host["PidsLimit"], json!(512));
        assert_eq!(host["CgroupParent"], "canoa.slice");
        assert_eq!(host["NetworkMode"], "canoa");
        assert!(
            host.get("PortBindings").is_none(),
            "nothing is published on a network of its own"
        );
        spec.network = "";
        let body = spec.compat_create();
        assert_eq!(body["HostConfig"]["NetworkMode"], "bridge");
        assert_eq!(
            body["HostConfig"]["PortBindings"],
            json!({"7870/tcp": [{"HostIp": "127.0.0.1", "HostPort": ""}]})
        );
    }

    #[test]
    fn podmans_form_carries_the_ids_to_map() {
        let person = person(Rights::RootAlias);
        let mut spec = spec(&person, &[]);
        spec.mapping = Some(Mapping {
            host_start: 2_200_458_752,
            size: 65536,
        });
        let body = spec.libpod_create();
        assert_eq!(
            body["idmappings"]["UIDMap"],
            json!([{"container_id": 0, "host_id": 2_200_458_752_u64, "size": 65536}])
        );
        assert_eq!(body["idmappings"]["GIDMap"], body["idmappings"]["UIDMap"]);
        assert_eq!(body["userns"], json!({"nsmode": "private"}));
        assert_eq!(
            body["volumes"],
            json!([{"Name": "canoa-home-7", "Dest": "/home/ana"}])
        );
        assert_eq!(body["Networks"], json!({"canoa": {}}));
        assert_eq!(body["env"]["CANOA_USER"], "ana");
    }

    #[test]
    fn the_key_travels_in_an_archive_only_the_person_reads() {
        let archive = key_archive(&"ab".repeat(32), 1000).expect("an archive");
        let mut read = tar::Archive::new(archive.as_slice());
        let entry = read
            .entries()
            .expect("entries")
            .next()
            .expect("one")
            .expect("entry");
        assert_eq!(entry.path().expect("path").to_string_lossy(), KEY_FILE);
        assert_eq!(entry.header().mode().expect("mode"), 0o400);
        assert_eq!(entry.header().uid().expect("uid"), 1000);
        assert_eq!(first_file(&archive), Some("ab".repeat(32)));
    }

    #[test]
    fn a_name_is_what_a_command_and_a_path_can_carry() {
        assert!(valid_name("ana.b-c_d"));
        for bad in ["", "1a", "-a", "a b", "a/b", &"x".repeat(33)] {
            assert!(!valid_name(bad), "{bad}");
        }
        assert!(valid_portal_id("lab-2"));
        assert!(!valid_portal_id("a b"));
    }
}
