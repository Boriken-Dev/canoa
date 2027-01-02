# `canoa-containers` — API header

Header-file-style reference for `canoa-containers`: Canoa's container controllers, the `docker` and `kubernetes` providers of the `instance_controller` kind, which run each person's host in a container of a Docker or Podman engine, or in a pod of a Kubernetes cluster, through its HTTP API, so they can be used without reading the source. It ships inside the package and is self-contained. Development documentation lives with the source at <https://github.com/Boriken-Dev/canoa>.

MSRV Rust 1.89. Version `0.0.0-alpha.0`, not published (`publish = false`). `#![forbid(unsafe_code)]`. Depends on `canoa` (features `instance-controller`, `network`), `coqui-acp-api`, `data-encoding`, `guamo`, `guatiao`, `httparse`, `serde_json`, `tar`, `tracing`, `ureq` and `url`; the `standin` feature adds `rcgen` and `rustls` (certificates for the stand-in cluster's TLS).

What a host loads is `library` (below). A provider keeps no state about people: the container or pod, the volume or claim that holds a home and the key a host is reached with are in the engine or cluster, found again by name and label, so a portal that starts again loses nothing.

## Exports

```rust
pub const LIBRARY: &str = "canoa-containers";   // the name `library` is registered under
pub const API_VERSION: &str = "v1.43";          // the engine API version every call but Podman's own create names

/// What a host links: handed to `Registry::register_local`.
pub fn library(host: guatiao::library::Host) -> Option<LibraryParts>;   // Docker and Kubernetes

pub struct DockerSettings { /* see "Settings" */ }   // `#[non_exhaustive]`, `deny_unknown_fields`
impl DockerSettings { pub fn new(image: impl Into<String>) -> Self }
pub struct Docker;                              // an `instance_controller`, id "docker"; `From<DockerSettings>` (never fails: bad settings are said by every call)

pub struct KubernetesSettings { /* see "Kubernetes settings" */ }   // `#[non_exhaustive]`, `deny_unknown_fields`
impl KubernetesSettings { pub fn new(image: impl Into<String>) -> Self }
pub struct Kubernetes;                          // an `instance_controller`, id "kubernetes"; `From<KubernetesSettings>` (never fails: bad settings are said by every call)
pub const RBAC_RULES: &[(&str, &[&str])];       // what the controller asks of the API, as a `Role` lists it: pods get/list/create/delete, secrets get/create/delete, persistentvolumeclaims get/list/create/delete

pub mod api {                                   // the engine's and the cluster's client
    pub enum Endpoint { Unix(PathBuf), Pipe(String), Http(String), Https(String) }   // `Endpoint::local()`, `Endpoint::parse(text)`
    pub struct Api;                             // `new(endpoint, timeout)`, `with_timeout`, `with_network(Arc<Network>)` (an `https` address's trust and client certificate), `with_bearer(Bearer)`, `with_base(path)`, `get`, `post`, `post_json`, `put_tar`, `delete`, `delete_json`; one request on one connection
    pub enum Bearer { Token(String), File(PathBuf), Env(String) }   // a file is read again for every request; sent only over TLS or to a loopback address
    pub struct Reply { pub status: u16, pub body: Vec<u8> }   // `json()`, `accept(&[statuses])`
    pub enum ApiError { Unreachable(String), Protocol(String), Status { status: u16, message: String } }
}

pub mod spec {                                  // what is asked of an engine, as JSON: no I/O
    pub struct Names;                           // `container()` = `canoa-p{slot}`, `volume()` = `canoa-home-{slot}`, `secret()` = `canoa-link-{slot}`; `canoa-{portal}-p{slot}` for a portal whose id is not `default`
    pub struct Spec<'a>;                        // `labels()`, `command()`, `environment()`, `compat_create()` (Docker's form), `libpod_create()` (Podman's own, which alone maps ids)
    pub fn key_archive(key_hex: &str, owner: u32) -> io::Result<Vec<u8>>;   // the tar that puts `/run/canoa/link.key` (mode 0400) in the container
    pub fn first_file(archive: &[u8]) -> Option<String>;
    pub fn host_command(name: &str, link_port: u16, idle_seconds: u64, key_file: Option<&str>) -> Vec<String>;   // the arguments of `canoa` that make the person's host, shared by both providers
}

pub mod pod {                                   // what the `kubernetes` provider asks a cluster for, as JSON: no I/O
    pub struct PodSpec<'a>;                     // `pod()`, `secret(key_hex)`, `claim()`, `labels()`
    pub enum PullPolicy { Never, IfNotPresent, Always }
    pub fn toleration(text: &str) -> Result<Value, String>;   // `KEY=VALUE:EFFECT` or `KEY:EFFECT`
    pub const PERSON_ANNOTATION: &str;  pub const NAME_ANNOTATION: &str;   // the person's key and name: a label's value cannot hold a `:`
}

pub mod kubeconfig {                            // a kubeconfig (YAML or JSON, read with serde-saphyr)
    pub struct Connection { pub server: String, pub ca_pem: Option<Vec<u8>>, pub client: Option<(Vec<u8>, Vec<u8>)>, pub bearer: Option<Bearer> }
    pub fn load(path: &Path, context: Option<&str>) -> Result<Connection, String>;
}
```

With `--features standin`:

```rust
pub mod standin {
    pub struct Standin;                         // a Docker or Podman engine on loopback (and on a Unix socket), stopped on drop
    impl Standin {
        pub fn docker() -> Self;                // no user namespace: the controller refuses it unless `with_option("name=userns")` or `"name=rootless"`
        pub fn podman() -> Self;
        pub fn with_option(self, option: &str) -> Self;      // a security option `GET /info` reports
        pub fn docker_on_socket(path: &Path) -> Self;        // Unix only
        pub fn url(&self) -> String;            // tcp://127.0.0.1:PORT, what `address` names
        pub fn add_image(&self, image: &str);  pub fn has_image(&self, image: &str) -> bool;
        pub fn fail_pulls(&self, why: &str);   pub fn fail(&self, method: &str, fragment: &str, status: u16);
        pub fn end_at_start(&self);             // a container starts and ends at once with status 1
        pub fn exit(&self, name: &str, code: i32);           // the host's own exit
        pub fn requests(&self) -> Vec<Recorded>;  pub fn calls(&self) -> Vec<String>;   // "METHOD /path", without the API version
        pub fn created(&self, name: &str) -> Option<(Value, bool)>;   // the create body, and whether it was Podman's own
        pub fn containers(&self) -> Vec<String>;  pub fn running(&self, name: &str) -> bool;  pub fn volumes(&self) -> Vec<String>;
        pub fn file_in(&self, name: &str) -> Option<(String, String, u32, u64)>;   // path, text, mode, owner
    }
}

pub mod kube_standin {
    pub struct Pki;                             // `new()`: an authority, a server certificate for 127.0.0.1 and a client certificate; `ca_pem()`, `client() -> (chain_pem, key_pem)`
    pub struct KubeStandin;                     // a cluster's API on loopback (pods, secrets, claims), stopped on drop
    impl KubeStandin {
        pub fn new() -> Self;                   // plain HTTP
        pub fn secure(pki: &Pki, client_certificates: bool) -> Self;   // TLS, and refuse a client with no certificate the authority signed
        pub fn url(&self) -> String;            // what `api` names
        pub fn require_token(&self, token: &str);                      // 401 for any other bearer token
        pub fn role(&self, rules: &[(&str, &[&str])]);                 // 403 for what no rule allows; `RBAC_RULES` is the controller's own
        pub fn stay_pending(&self);  pub fn waiting(&self, reason: &str, message: &str);  pub fn drop_host_users(&self);
        pub fn exit(&self, pod: &str, code: i32);                      // the host's own exit
        pub fn fail(&self, method: &str, fragment: &str, status: u16);
        pub fn requests(&self) -> Vec<KubeRecorded>;  pub fn calls(&self) -> Vec<String>;   // "METHOD /resource[/name]", without the namespace
        pub fn pod(&self, name: &str) -> Option<Value>;  pub fn pods(&self) -> Vec<String>;  pub fn secrets(&self) -> Vec<String>;  pub fn claims(&self) -> Vec<String>;
        pub fn secret_text(&self, name: &str) -> Option<String>;
    }
}
```

## Settings

`[portal.instances] controller = "docker"` with these keys under `[portal.instances.settings]` (the host checks them against the provider's schema; a bad value stops the portal before it binds):

| key | default | meaning |
| --- | --- | --- |
| `image` | required | the person's host image; a digest (`registry/canoa@sha256:...`) is what a portal should name |
| `pull` | `missing` | `never` (an absent image is `GONE`, naming it), `missing`, `always` |
| `socket` / `address` | the engine's local address | a Unix socket path or `\\.\pipe\NAME` / `unix:///path`, `npipe:////./pipe/NAME`, `tcp://HOST:PORT` (plain), `https://HOST:PORT` (the host's `batey_net::network::Network`: system trust and client certificate, or those of `ca_file`, `cert_file`); not both |
| `ca_file`, `cert_file`, `key_file` | none | for an `https` address only: the file whose certificates are the engine's only trust (the system's when unset); the client certificate as a PEM file with its key, or with the key in `key_file` |
| `engine` | detected | `docker` or `podman`; a mismatch with what the engine says is refused |
| `network` | empty | the network the portal and instances share (the instance is reached by its name); empty publishes the host port on `127.0.0.1` only |
| `parent`, `runtime` | none | the cgroup the instances sit under, the OCI runtime |
| `labels` | none | `KEY=VALUE` added to every instance and volume; `canoa.dev/` keys are refused |
| `portal_id` | `default` | the value of `canoa.dev/portal`: what this portal made; two portals on one engine never touch each other's |
| `link_port` | 7870 | the port the host listens on in the container |
| `instance_memory` | `false` | an instance store in a tmpfs of `storage_bytes` |
| `api_version` | `v1.43` | |
| `timeout_seconds`, `pull_timeout_seconds` | 60, 900 | per call |

## Kubernetes settings

`[portal.instances] controller = "kubernetes"` with these keys under `[portal.instances.settings]`. Where the cluster is comes from, in order: `kubeconfig`; else `api`; else the service account of the pod the portal runs in (`KUBERNETES_SERVICE_HOST` and `_PORT`, `ca.crt` and the projected `token`, read again for every request).

| key | default | meaning |
| --- | --- | --- |
| `kubeconfig`, `context` | none | an absolute path to a kubeconfig (YAML or JSON); its current context, or `context`: the cluster's server and certificate authority, a token, a token file or a client certificate. A login that runs a program (`exec`, `auth-provider`) and a user name and password are refused. `insecure-skip-tls-verify` is carried out (the cluster's certificate is not checked) unless the policy in force (`canoa::policy::current()`, rule `kubernetes.verify_server`) refuses it, as the shipped one does, naming the policy and the rule. Not with `api` |
| `api`, `ca_file`, `token_env`, `token_file` | none | the API server (`https://HOST:PORT[/path]`; plain `http` beyond this computer and a login in the address are the policy's: `kubernetes.plain_http` and `address.login`, refused by the shipped policy), the file whose certificates are its only trust (the system's when unset), the environment variable or file that holds the bearer token (never a setting) |
| `namespace` | `canoa-people` | where the pods, secrets and claims are |
| `image`, `pull` | required, `missing` | `never` (`Never`), `missing` (`IfNotPresent`), `always`; the kubelet pulls, so `never` with an absent image is `GONE` naming the image |
| `pull_secret`, `storage_class`, `runtime_class` | none | an `imagePullSecret`, the claim's class (the cluster's default when unset), the pod's runtime class |
| `node_selector`, `tolerations`, `labels` | none | `KEY=VALUE`; `KEY=VALUE:EFFECT` or `KEY:EFFECT`; `KEY=VALUE` (`canoa.dev/` keys are refused) |
| `portal_id` | `default` | the value of `canoa.dev/portal`; lower-case letters, digits and `-`; two portals in one namespace never touch each other's |
| `link_port`, `instance_memory` | 7870, `false` | the port the host listens on; an instance store in an `emptyDir` of memory |
| `timeout_seconds`, `start_seconds` | 60, 180 | per call; how long a pod may take to run its host, the pull included |

## Behavior

- **`describe`** runs nothing: storage `Persistent` and `Instance`, link `Tcp` only. `maps` follow `engine`: Docker `per_person: false`, Podman `per_person: true`, unset both.
- **`start`** needs the link's key (`Start.secret`, 64 hex digits) and a name a container can carry. It asks the engine its kind (`GET /version`) and namespaces (`GET /info`, once), then: an instance of this person already running with this key stays; any other is stopped and removed; the image is pulled as `pull` says; the person's volume `canoa-home-SLOT` is made when absent (labelled); the container is created, the key is put at `/run/canoa/link.key` (tar, mode 0400, owner the person's inner id: 0, or 1000 with `sudo`) and the container is started. A failure after the create removes the container and keeps the volume. The key is in no environment variable, command, label or create body.
- **The container**: user `0:0` (`canoa container-entry` makes the person and becomes the host with `serve --portal /run/canoa/NAME --portal-user NAME --portal-namespace --portal-link tcp:PORT --portal-idle N --supervised`); `CANOA_USER` and `CANOA_RIGHTS`; a read-only root file system; tmpfs `/run/canoa` and `/tmp`; the home at `/home/NAME`; all capabilities dropped and `no-new-privileges` (a person with `sudo` gets `CHOWN`, `DAC_OVERRIDE`, `FOWNER`, `SETUID`, `SETGID`, `AUDIT_WRITE` and no `no-new-privileges`); `Memory`, `NanoCpus`, `PidsLimit` from `Start.limits`; restart `on-failure`. The image's entry point must be `canoa`.
- **Whose root**: Docker without `userns-remap` or rootless mode, and rootful Podman handed no `Start.id_map`, are `UNSUPPORTED` before anything is made. Podman with an `id_map` is created through its own endpoint (`/v5.0.0/libpod/containers/create`) with `idmappings` (`host_id` = `outer_start`; a rootless engine counts from its own range, `1 + slot * size`). Docker with an `id_map` ignores it and logs that every person shares the daemon's range.
- **`stop`** stops and removes the container (`v=true`, so an instance store goes with it) and never the volume; absent is done. **`status`** maps the engine's state; while running it reads the key back from the container so a portal that started again recovers the link; `activity` is `None` (the portal asks the host). **`list`** is every container and every volume labelled with this portal's id; a volume with no container is `Absent`. **`remove_storage`** is refused (`BAD_VALUE`) while the instance runs, removes an ended one, and is `NOT_FOUND` for a person with no volume.
- Errors: an engine that cannot be reached is `GONE`; one that refuses is `INTERNAL` with its own `message`; a container this portal did not make for the person under the name is `BAD_VALUE`.

### Kubernetes behavior

- **`describe`** runs nothing: storage `Persistent` and `Instance`, link `Tcp` only, `maps.root` (the kubelet gives each pod a range of its own and maps its root into it; the portal does not choose it, so `per_person` is false and `Start.id_map` is ignored).
- **`start`** needs the key (64 hex digits) and a name a pod can carry. It looks for the person's pod (`GET pods/canoa-p<slot>`; `canoa-<portal>-p<slot>` for a portal whose id is not `default`): one that runs with this key stays; any other is ended (its name waited for) and made again. Then: the claim `canoa-home-<slot>` (`ReadWriteOnce`, `storage_bytes` or 5 GiB, `storage_class`) is made when absent; the secret `canoa-link-<slot>` holds the key; the pod is made and waited for until its container runs and the cluster has given it an address, which is the link (`Tcp` at `status.podIP`). A failure after the secret removes the pod and the secret and keeps the claim. A node that will not pull the image (`ErrImageNeverPull`, `ErrImagePull`, `ImagePullBackOff`, `InvalidImageName`, `CreateContainer*Error`) or a host that ends as it starts (`CrashLoopBackOff`) fails at once and says so; a pod that does not run in `start_seconds` says why it is not scheduled.
- **The pod** is a bare `Pod` (the portal is the controller) with `hostUsers: false`, `restartPolicy: OnFailure`, no service account token, no service links, no host network, PID or IPC, a read-only root with the home, `/run/canoa` and `/tmp` writable, every capability dropped (a person with `sudo` gets `CHOWN`, `DAC_OVERRIDE`, `FOWNER`, `SETUID`, `SETGID`, `AUDIT_WRITE`, privilege escalation allowed and `fsGroup: 1000`), the runtime's default seccomp profile, and `resources.limits` of `cpu` and `memory` from `Start.limits` (the pod's process limit is the node's `podPidsLimit`: `Limits.pids` is not asked of the cluster). The host reads its key from the secret mounted at `/run/canoa/link/key` (`--portal-link-key`; mode 0400, 0440 for `sudo`). The key is in no environment variable, argument, label, annotation or pod field. The person's key and name are annotations (a label's value cannot hold a `:`); the portal, slot and storage mode are labels.
- **A cluster that does not keep `hostUsers: false`** (an API server that does not know the field drops it) is `UNSUPPORTED` right after the pod is made, which is removed: root inside would be the node's root.
- **`stop`** ends the pod (`gracePeriodSeconds`), waits until its name is free and removes the secret; never the claim; absent is done (a key left by a pod already gone is removed). **`status`** maps the pod's phase (`Pending` is `Starting`, `Running` is `Running` unless its container waits in `CrashLoopBackOff`, `Succeeded` is `Exited(0)`, `Failed` is `Exited(code)`, a deletion in progress is `Stopping`); while running it reads the key back from the secret. **`list`** is every pod and claim labelled with this portal's id; a claim with no pod is `Absent`. **`remove_storage`** is refused (`BAD_VALUE`) while the pod runs, removes an ended one and the claim, and is `NOT_FOUND` for a person with no claim.
- **Errors**: a cluster that cannot be reached, answers `429`, `502` to `504`, or refuses for a quota is `GONE`; any other refusal is `INTERNAL` with its own `message` (a `403` names the resource the `Role` lacks); a pod this portal did not make for the person under the name is `BAD_VALUE`.

## Gotchas

- The files that run the portal with these controllers are in the repository's `packaging/container/` (`Containerfile`, `compose.yaml`, `kubernetes.yaml`, `portal/`): the image's `/etc/passwd`, `/etc/group` and `/etc/sudoers` are links into `/run/canoa/etc`, and the manifest's `Role` is `RBAC_RULES`. `tests/deploy_files.rs` holds them to this crate's settings, names and ports; none has been run against a real Docker, rootful Podman or cluster.
- Run against a real rootless Podman 5.8.9 (a throwaway image whose entry point sleeps): the libpod create body is honoured (`idmappings` gave `0 1001 1000`, limits, labels, read-only root, `no-new-privileges`, capabilities dropped), the key's archive PUT into the created container works under a read-only root with `/run/canoa` a tmpfs (file mode 0400, owner the person's root), and a new volume is owned by the person's root (`0:0`, mode 755). Docker itself and rootful Podman have not been run; the two ignored tests (`a_real_engine_runs_the_instance_and_keeps_the_home`, `a_real_podman_maps_the_persons_ids_and_the_key_and_home_belong_to_them`) are how to run them (`CANOA_TEST_CONTAINER_ADDRESS`, `CANOA_TEST_CONTAINER_IMAGE`, and for the second `CANOA_TEST_CONTAINER_PROGRAM`, the `podman` program).
- `storage_bytes` is a limit only for an instance store in memory; a volume of the engine has no size.
- A named pipe has no read timeout in the standard library: a hung engine on Windows is not cut off. Unix sockets and TCP are.
- `https` goes through the host's `batey_net::network::Network` (system trust and client certificate, and its proxy), unless `ca_file` or a client certificate is named: those make a network of their own that trusts exactly that authority (`canoa::network::with_pinned_trust`). Only the Kubernetes stand-in speaks TLS; the Docker stand-in does not, so `docker`'s `ca_file`, `cert_file` and `key_file` are checked for their settings only.
- The Kubernetes provider is checked against a stand-in cluster API, not a real cluster: whether a node keeps `hostUsers: false`, whether a claim's storage class supports ID-mapped mounts, and whether a secret's mode is readable by the person's id (`fsGroup` for `sudo`) are the real-cluster test's to show (`a_real_cluster_runs_the_instance_and_keeps_the_home`, ignored: `CANOA_TEST_KUBECONFIG`, `CANOA_TEST_KUBE_NAMESPACE`, `CANOA_TEST_KUBE_IMAGE`). It needs Kubernetes 1.30 or later with `hostUsers` on, containerd 2.0 or CRI-O 1.25, `runc` 1.2 or `crun` 1.9, and a `kubelet` entry in `/etc/subuid` and `/etc/subgid`.
- A kubeconfig is read with `serde-saphyr` into the fields the provider uses; the rest of the file is ignored, and a file that cannot be read is refused with its name and the reader's message.
- A token is sent only over TLS or to a loopback address; a plain `http` API server is accepted only on this computer. `KUBERNETES_SERVICE_HOST` is not read by any test: the in-cluster path is the real-cluster test's.
