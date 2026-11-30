# `canoa-containers` — API header

Header-file-style reference for `canoa-containers`: Canoa's container controller, the `docker` provider of the `instance_controller` kind, which runs each person's host in a container of a Docker or Podman engine through the engine's HTTP API, so it can be used without reading its source. It ships inside the package and is self-contained. Development documentation lives with the source at <https://github.com/Boriken-Dev/canoa>.

MSRV Rust 1.89. Version `0.0.0-alpha.0`, not published (`publish = false`). `#![forbid(unsafe_code)]`. Depends on `canoa` (features `instance-controller`, `network`), `coqui-acp-api`, `guatiao`, `httparse`, `serde_json`, `tar`, `tracing`, `ureq` and `url`; the `standin` feature adds nothing.

What a host loads is `library` (below). The provider keeps no state about people: the container, the volume that holds a home and the key a host is reached with are in the engine, found again by name and label, so a portal that starts again loses nothing.

## Exports

```rust
pub const LIBRARY: &str = "canoa-containers";   // the name `library` is registered under
pub const API_VERSION: &str = "v1.43";          // the engine API version every call but Podman's own create names

/// What a host links: handed to `Registry::register_local`.
pub fn library(host: guatiao::library::Host) -> Option<LibraryParts>;   // Docker

pub struct DockerSettings { /* see "Settings" */ }   // `#[non_exhaustive]`, `deny_unknown_fields`
impl DockerSettings { pub fn new(image: impl Into<String>) -> Self }
pub struct Docker;                              // an `instance_controller`, id "docker"; `From<DockerSettings>` (never fails: bad settings are said by every call)

pub mod api {                                   // the engine client
    pub enum Endpoint { Unix(PathBuf), Pipe(String), Http(String), Https(String) }   // `Endpoint::local()`, `Endpoint::parse(text)`
    pub struct Api;                             // `new(endpoint, timeout)`, `with_timeout`, `get`, `post`, `post_json`, `put_tar`, `delete`; one request on one connection
    pub struct Reply { pub status: u16, pub body: Vec<u8> }   // `json()`, `accept(&[statuses])`
    pub enum ApiError { Unreachable(String), Protocol(String), Status { status: u16, message: String } }
}

pub mod spec {                                  // what is asked of an engine, as JSON: no I/O
    pub struct Names;                           // `container()` = `canoa-p{slot}`, `volume()` = `canoa-home-{slot}`; `canoa-{portal}-p{slot}` for a portal whose id is not `default`
    pub struct Spec<'a>;                        // `labels()`, `command()`, `environment()`, `compat_create()` (Docker's form), `libpod_create()` (Podman's own, which alone maps ids)
    pub fn key_archive(key_hex: &str, owner: u32) -> io::Result<Vec<u8>>;   // the tar that puts `/run/canoa/link.key` (mode 0400) in the container
    pub fn first_file(archive: &[u8]) -> Option<String>;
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
```

## Settings

`[portal.instances] controller = "docker"` with these keys under `[portal.instances.settings]` (the host checks them against the provider's schema; a bad value stops the portal before it binds):

| key | default | meaning |
| --- | --- | --- |
| `image` | required | the person's host image; a digest (`registry/canoa@sha256:...`) is what a portal should name |
| `pull` | `missing` | `never` (an absent image is `GONE`, naming it), `missing`, `always` |
| `socket` / `address` | the engine's local address | a Unix socket path or `\\.\pipe\NAME` / `unix:///path`, `npipe:////./pipe/NAME`, `tcp://HOST:PORT` (plain), `https://HOST:PORT` (the host's `Network`: system trust and client certificate); not both |
| `engine` | detected | `docker` or `podman`; a mismatch with what the engine says is refused |
| `network` | empty | the network the portal and instances share (the instance is reached by its name); empty publishes the host port on `127.0.0.1` only |
| `parent`, `runtime` | none | the cgroup the instances sit under, the OCI runtime |
| `labels` | none | `KEY=VALUE` added to every instance and volume; `canoa.dev/` keys are refused |
| `portal_id` | `default` | the value of `canoa.dev/portal`: what this portal made; two portals on one engine never touch each other's |
| `link_port` | 7870 | the port the host listens on in the container |
| `instance_memory` | `false` | an instance store in a tmpfs of `storage_bytes` |
| `api_version` | `v1.43` | |
| `timeout_seconds`, `pull_timeout_seconds` | 60, 900 | per call |

## Behavior

- **`describe`** runs nothing: storage `Persistent` and `Instance`, link `Tcp` only. `maps` follow `engine`: Docker `per_person: false`, Podman `per_person: true`, unset both.
- **`start`** needs the link's key (`Start.secret`, 64 hex digits) and a name a container can carry. It asks the engine its kind (`GET /version`) and namespaces (`GET /info`, once), then: an instance of this person already running with this key stays; any other is stopped and removed; the image is pulled as `pull` says; the person's volume `canoa-home-SLOT` is made when absent (labelled); the container is created, the key is put at `/run/canoa/link.key` (tar, mode 0400, owner the person's inner id: 0, or 1000 with `sudo`) and the container is started. A failure after the create removes the container and keeps the volume. The key is in no environment variable, command, label or create body.
- **The container**: user `0:0` (`canoa container-entry` makes the person and becomes the host with `serve --portal /run/canoa/NAME --portal-user NAME --portal-namespace --portal-link tcp:PORT --portal-idle N --supervised`); `CANOA_USER` and `CANOA_RIGHTS`; a read-only root file system; tmpfs `/run/canoa` and `/tmp`; the home at `/home/NAME`; all capabilities dropped and `no-new-privileges` (a person with `sudo` gets `CHOWN`, `DAC_OVERRIDE`, `FOWNER`, `SETUID`, `SETGID`, `AUDIT_WRITE` and no `no-new-privileges`); `Memory`, `NanoCpus`, `PidsLimit` from `Start.limits`; restart `on-failure`. The image's entry point must be `canoa`.
- **Whose root**: Docker without `userns-remap` or rootless mode, and rootful Podman handed no `Start.id_map`, are `UNSUPPORTED` before anything is made. Podman with an `id_map` is created through its own endpoint (`/v5.0.0/libpod/containers/create`) with `idmappings` (`host_id` = `outer_start`; a rootless engine counts from its own range, `1 + slot * size`). Docker with an `id_map` ignores it and logs that every person shares the daemon's range.
- **`stop`** stops and removes the container (`v=true`, so an instance store goes with it) and never the volume; absent is done. **`status`** maps the engine's state; while running it reads the key back from the container so a portal that started again recovers the link; `activity` is `None` (the portal asks the host). **`list`** is every container and every volume labelled with this portal's id; a volume with no container is `Absent`. **`remove_storage`** is refused (`BAD_VALUE`) while the instance runs, removes an ended one, and is `NOT_FOUND` for a person with no volume.
- Errors: an engine that cannot be reached is `GONE`; one that refuses is `INTERNAL` with its own `message`; a container this portal did not make for the person under the name is `BAD_VALUE`.

## Gotchas

- Run against a real rootless Podman 5.8.9 (a throwaway image whose entry point sleeps): the libpod create body is honoured (`idmappings` gave `0 1001 1000`, limits, labels, read-only root, `no-new-privileges`, capabilities dropped), the key's archive PUT into the created container works under a read-only root with `/run/canoa` a tmpfs (file mode 0400, owner the person's root), and a new volume is owned by the person's root (`0:0`, mode 755). Docker itself and rootful Podman have not been run; the two ignored tests (`a_real_engine_runs_the_instance_and_keeps_the_home`, `a_real_podman_maps_the_persons_ids_and_the_key_and_home_belong_to_them`) are how to run them (`CANOA_TEST_CONTAINER_ADDRESS`, `CANOA_TEST_CONTAINER_IMAGE`, and for the second `CANOA_TEST_CONTAINER_PROGRAM`, the `podman` program).
- `storage_bytes` is a limit only for an instance store in memory; a volume of the engine has no size.
- A named pipe has no read timeout in the standard library: a hung engine on Windows is not cut off. Unix sockets and TCP are.
- `https` goes through the host's `Network`, which takes the system's trust and client certificate; its settings have no CA file or client certificate of their own.
