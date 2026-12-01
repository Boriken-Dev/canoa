//! The `docker` provider of the `instance_controller` kind: one person's host in one container of a Docker or Podman engine, made
//! and ended through the engine's HTTP API.
//!
//! The portal reaches the host over a TCP address with a key only the portal and that container hold, so nothing here needs the
//! portal and the engine to share a file system, a user or a namespace.

use alloc::sync::Arc;
use canoa::reach::HostReach;
use core::time::Duration;
use std::sync::{Mutex, PoisonError};

use canoa::instance_controller::{
    ControllerInfo, InstanceController, Link, LinkKind, LinkSecret, Listed, Maps, RemoveStorage,
    Start, Started, State, Status, StatusOf, Stop, Storage, StorageState, bad_value, internal,
    not_found, unavailable, unsupported,
};
use coqui_acp_api::guatiao::library::ProviderError;
use coqui_acp_api::guatiao::{FromValue, Provider, Schema, ToValue};
use serde_json::{Value, json};

use crate::api::{Api, ApiError, Endpoint};
use crate::spec::{
    KEY_FILE, Mapping, NAME_LABEL, Names, PERSON_LABEL, PORTAL_LABEL, RUN_DIR, SLOT_LABEL,
    STORAGE_LABEL, Spec, first_file, inner_id, key_archive, valid_name, valid_portal_id,
};

/// The version of the engine's API every call but Podman's own create names.
pub const API_VERSION: &str = "v1.43";

/// The version Podman's own API is called under.
const LIBPOD_VERSION: &str = "v5.0.0";

fn default_pull() -> String {
    String::from("missing")
}

fn default_portal_id() -> String {
    String::from("default")
}

const fn default_port() -> u64 {
    7870
}

fn default_api_version() -> String {
    String::from(API_VERSION)
}

const fn default_timeout() -> u64 {
    60
}

const fn default_pull_timeout() -> u64 {
    900
}

/// What the `docker` controller is configured with (`[portal.instances.settings]`).
#[derive(ToValue, FromValue, Schema, Debug, Clone, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao, deny_unknown_fields)]
#[non_exhaustive]
pub struct DockerSettings {
    /// A Unix socket path or a Windows named pipe (`\\.\pipe\docker_engine`): the engine's own local address. Neither this nor
    /// `address` reaches the local engine's default.
    pub socket: Option<String>,
    /// Where the engine is, as `unix:///path`, `npipe:////./pipe/NAME`, `tcp://HOST:PORT` or `https://HOST:PORT`.
    pub address: Option<String>,
    /// For an `https` address: the file whose certificates are the only ones the engine's is trusted by (the system's trust when
    /// unset).
    pub ca_file: Option<String>,
    /// For an `https` address: the client certificate the engine asks for, as a PEM file with its key (or without it when
    /// `key_file` names the key).
    pub cert_file: Option<String>,
    /// For an `https` address: the client certificate's unencrypted private key, when it is in a file of its own.
    pub key_file: Option<String>,
    /// `docker` or `podman`; unset, the engine says which it is.
    pub engine: Option<String>,
    /// The image of the person's host: a digest (`registry/canoa@sha256:...`) is what a portal should name.
    pub image: String,
    /// `never`, `missing` or `always`: when the engine pulls the image.
    #[map(default = default_pull())]
    pub pull: String,
    /// The network the portal and the instances share; the instance is reached by its name on it. Empty publishes the host's port
    /// on `127.0.0.1` only, for a portal that runs on the machine.
    #[map(default)]
    pub network: String,
    /// The cgroup the instances sit under (a slice), the counterpart of the system controller's.
    pub parent: Option<String>,
    /// The OCI runtime, when not the engine's default.
    pub runtime: Option<String>,
    /// Labels added to every instance and volume, as `KEY=VALUE`; the labels that start with `canoa.dev/` are the controller's.
    #[map(default)]
    pub labels: Vec<String>,
    /// The id of this portal, which marks what it made, so that two portals on one engine never touch each other's.
    #[map(default = default_portal_id())]
    pub portal_id: String,
    /// The port the host listens on inside the container.
    #[map(default = default_port())]
    pub link_port: u64,
    /// Keep an instance store in memory (a tmpfs, as large as the storage size) rather than on the engine's disk.
    #[map(default)]
    pub instance_memory: bool,
    /// The version of the engine's API that is called.
    #[map(default = default_api_version())]
    pub api_version: String,
    /// How long a call to the engine may take.
    #[map(default = default_timeout())]
    pub timeout_seconds: u64,
    /// How long a pull of the image may take.
    #[map(default = default_pull_timeout())]
    pub pull_timeout_seconds: u64,
}

impl DockerSettings {
    /// Settings that run `image` on the engine at its default local address.
    #[must_use]
    pub fn new(image: impl Into<String>) -> Self {
        Self {
            socket: None,
            address: None,
            ca_file: None,
            cert_file: None,
            key_file: None,
            engine: None,
            image: image.into(),
            pull: default_pull(),
            network: String::new(),
            parent: None,
            runtime: None,
            labels: Vec::new(),
            portal_id: default_portal_id(),
            link_port: default_port(),
            instance_memory: false,
            api_version: default_api_version(),
            timeout_seconds: default_timeout(),
            pull_timeout_seconds: default_pull_timeout(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Pull {
    Never,
    Missing,
    Always,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Wanted {
    Auto,
    Docker,
    Podman,
}

/// What the engine's user namespaces do for the root of a container.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Namespace {
    /// Nothing: root inside is root on the machine.
    None,
    /// The daemon maps every container's ids by one map (`userns-remap`).
    Remapped,
    /// The engine runs as an account, and root inside is that account.
    Rootless,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Facts {
    podman: bool,
    namespace: Namespace,
}

/// The `docker` controller. It keeps no state but what it learned of the engine: everything about a person is in the engine.
#[derive(Clone, Debug, Provider)]
#[provider(InstanceController, id = "docker", config = DockerSettings, crate = ::coqui_acp_api::guatiao)]
pub struct Docker {
    api: Api,
    pull_api: Api,
    version: String,
    wanted: Wanted,
    image: String,
    pull: Pull,
    network: String,
    parent: Option<String>,
    runtime: Option<String>,
    labels: Vec<(String, String)>,
    portal: String,
    link_port: u16,
    instance_memory: bool,
    /// Why the settings cannot be used, said by every call.
    problem: Option<String>,
    facts: Arc<Mutex<Option<Facts>>>,
}

pub(crate) fn image_is_a_name(image: &str) -> bool {
    !image.is_empty()
        && image.len() <= 255
        && image
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-' | ':' | '/' | '@'))
}

fn problem_of(settings: &DockerSettings) -> Result<(Endpoint, Wanted, Pull, u16), String> {
    let endpoint = match (&settings.socket, &settings.address) {
        (Some(_), Some(_)) => {
            return Err(String::from(
                "socket and address are alternatives: name one",
            ));
        }
        (Some(socket), None) => {
            let socket = socket.trim();
            if socket.starts_with('/') {
                Endpoint::Unix(socket.into())
            } else if socket.starts_with("\\\\") {
                Endpoint::Pipe(socket.to_owned())
            } else {
                return Err(String::from(
                    "socket: an absolute path or a named pipe (\\\\.\\pipe\\NAME)",
                ));
            }
        }
        (None, Some(address)) => {
            Endpoint::parse(address).map_err(|why| format!("address: {why}"))?
        }
        (None, None) => Endpoint::local(),
    };
    let wanted = match settings.engine.as_deref() {
        None | Some("auto") => Wanted::Auto,
        Some("docker") => Wanted::Docker,
        Some("podman") => Wanted::Podman,
        Some(other) => return Err(format!("engine: `{other}` is not docker or podman")),
    };
    let pull = match settings.pull.as_str() {
        "never" => Pull::Never,
        "missing" => Pull::Missing,
        "always" => Pull::Always,
        other => return Err(format!("pull: `{other}` is not never, missing or always")),
    };
    if !image_is_a_name(&settings.image) {
        return Err(String::from(
            "image: a name such as registry/canoa@sha256:...",
        ));
    }
    if !valid_portal_id(&settings.portal_id) {
        return Err(String::from(
            "portal_id: letters, digits, `_`, `.` and `-`, at most 32",
        ));
    }
    let port = u16::try_from(settings.link_port)
        .ok()
        .filter(|port| *port != 0)
        .ok_or_else(|| String::from("link_port: a port, 1 to 65535"))?;
    if settings.timeout_seconds == 0 || settings.pull_timeout_seconds == 0 {
        return Err(String::from("timeout_seconds: at least 1"));
    }
    if !settings.api_version.starts_with('v')
        || !settings.api_version[1..]
            .chars()
            .all(|c| c.is_ascii_digit() || c == '.')
    {
        return Err(String::from("api_version: such as v1.43"));
    }
    if settings.network.chars().any(char::is_whitespace) {
        return Err(String::from("network: a network's name, or empty"));
    }
    if !matches!(endpoint, Endpoint::Https(_))
        && (settings.ca_file.is_some()
            || settings.cert_file.is_some()
            || settings.key_file.is_some())
    {
        return Err(String::from(
            "ca_file, cert_file and key_file: for an https address only",
        ));
    }
    Ok((endpoint, wanted, pull, port))
}

impl From<DockerSettings> for Docker {
    fn from(settings: DockerSettings) -> Self {
        let checked = problem_of(&settings);
        let (endpoint, wanted, pull, port, problem) = match checked {
            Ok((endpoint, wanted, pull, port)) => (endpoint, wanted, pull, port, None),
            Err(why) => (
                Endpoint::local(),
                Wanted::Auto,
                Pull::Missing,
                7870,
                Some(why),
            ),
        };
        let mut labels = Vec::new();
        let mut problem = problem;
        for each in &settings.labels {
            match each.split_once('=') {
                Some((key, value)) if !key.is_empty() && !key.starts_with("canoa.dev/") => {
                    labels.push((key.to_owned(), value.to_owned()));
                }
                _ => {
                    problem.get_or_insert_with(|| {
                        format!("labels: `{each}` is not KEY=VALUE with a key outside canoa.dev/")
                    });
                }
            }
        }
        let call = Duration::from_secs(settings.timeout_seconds.max(1));
        let mut api = Api::new(endpoint, call);
        if problem.is_none() {
            match crate::tls::network(
                settings.ca_file.as_deref(),
                settings.cert_file.as_deref(),
                settings.key_file.as_deref(),
            ) {
                Ok(Some(network)) => api = api.with_network(network),
                Ok(None) => {}
                Err(why) => problem = Some(why),
            }
        }
        Self {
            pull_api: api.with_timeout(Duration::from_secs(settings.pull_timeout_seconds.max(1))),
            api,
            version: settings.api_version,
            wanted,
            image: settings.image,
            pull,
            network: settings.network,
            parent: settings.parent.filter(|parent| !parent.is_empty()),
            runtime: settings.runtime.filter(|runtime| !runtime.is_empty()),
            labels,
            portal: settings.portal_id,
            link_port: port,
            instance_memory: settings.instance_memory,
            problem,
            facts: Arc::new(Mutex::new(None)),
        }
    }
}

/// A call's failure as the kind says it: an engine that cannot be reached is `GONE`, one that refuses is its own words.
fn engine(what: &str, error: &ApiError) -> ProviderError {
    if error.is_unreachable() {
        unavailable(format!("{what}: {error}"))
    } else {
        internal(format!("{what}: {error}"))
    }
}

/// Seconds since the Unix epoch of an RFC 3339 time as an engine writes it (`2026-11-30T10:20:30.123456789Z`); `None` for the zero
/// time `0001-01-01T00:00:00Z` or anything else.
pub(crate) fn parse_time(text: &str) -> Option<i64> {
    let (date, time) = text.split_once('T')?;
    let mut date = date.split('-');
    let year: i64 = date.next()?.parse().ok()?;
    let month: i64 = date.next()?.parse().ok()?;
    let day: i64 = date.next()?.parse().ok()?;
    if year < 1970 {
        return None;
    }
    let time = time.get(..8)?;
    let mut parts = time.split(':');
    let hour: i64 = parts.next()?.parse().ok()?;
    let minute: i64 = parts.next()?.parse().ok()?;
    let second: i64 = parts.next()?.parse().ok()?;
    // Days from the civil date, the proleptic Gregorian count.
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let year_of_era = year - era * 400;
    let day_of_year = (153 * (if month > 2 { month - 3 } else { month + 9 }) + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    let days = era * 146_097 + day_of_era - 719_468;
    Some(days * 86_400 + hour * 3600 + minute * 60 + second)
}

fn state_named(name: &str, code: Option<i32>) -> State {
    match name {
        "running" | "paused" => State::Running,
        "created" | "restarting" => State::Starting,
        "removing" => State::Stopping,
        "exited" => State::Exited { code },
        "dead" => State::Failed,
        _ => State::Absent,
    }
}

fn text<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    value.get(key).and_then(Value::as_str)
}

impl Docker {
    fn ready(&self) -> Result<(), ProviderError> {
        self.problem
            .as_ref()
            .map_or(Ok(()), |why| Err(bad_value(why)))
    }

    fn v(&self, path: &str) -> String {
        format!("/{}{path}", self.version)
    }

    fn names(&self, slot: u32) -> Names {
        Names::new(&self.portal, slot)
    }

    fn lock_facts(&self) -> std::sync::MutexGuard<'_, Option<Facts>> {
        self.facts.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// What the engine is, learned once: which engine, and what its namespaces do for the root of a container.
    fn facts(&self) -> Result<Facts, ProviderError> {
        if let Some(facts) = *self.lock_facts() {
            return Ok(facts);
        }
        let version = self
            .api
            .get(&self.v("/version"), &[])
            .and_then(|reply| reply.accept(&[200]))
            .and_then(|reply| reply.json())
            .map_err(|error| engine("asking the engine its version", &error))?;
        let podman = version
            .get("Components")
            .and_then(Value::as_array)
            .is_some_and(|parts| {
                parts
                    .iter()
                    .any(|part| text(part, "Name").is_some_and(|name| name.contains("Podman")))
            });
        match (self.wanted, podman) {
            (Wanted::Docker, true) => {
                return Err(bad_value(
                    "engine is docker, but the engine at that address is Podman",
                ));
            }
            (Wanted::Podman, false) => {
                return Err(bad_value(
                    "engine is podman, but the engine at that address is not",
                ));
            }
            _ => {}
        }
        let info = self
            .api
            .get(&self.v("/info"), &[])
            .and_then(|reply| reply.accept(&[200]))
            .and_then(|reply| reply.json())
            .map_err(|error| engine("asking the engine about itself", &error))?;
        let options: Vec<&str> = info
            .get("SecurityOptions")
            .and_then(Value::as_array)
            .map(|options| options.iter().filter_map(Value::as_str).collect())
            .unwrap_or_default();
        let namespace = if options
            .iter()
            .any(|option| option.contains("name=rootless"))
        {
            Namespace::Rootless
        } else if options.iter().any(|option| option.contains("name=userns")) {
            Namespace::Remapped
        } else {
            Namespace::None
        };
        let facts = Facts { podman, namespace };
        *self.lock_facts() = Some(facts);
        Ok(facts)
    }

    /// Whether the engine keeps a person's root from being the machine's, and the ids to map where it can map them.
    fn mapping(&self, facts: Facts, request: &Start) -> Result<Option<Mapping>, ProviderError> {
        if let Some(map) = &request.id_map
            && map.inner_start != 0
        {
            return Err(unsupported(
                "the controller maps the person's root: the ids inside start at 0",
            ));
        }
        if facts.podman {
            return match (&request.id_map, facts.namespace) {
                (Some(map), Namespace::Rootless) => Ok(Some(Mapping {
                    // A rootless engine counts ids from the first of the account's own range: the slice of the person's slot, after
                    // the id the account itself is.
                    host_start: 1 + u64::from(request.person.slot) * u64::from(map.size),
                    size: map.size,
                })),
                (Some(map), _) => Ok(Some(Mapping {
                    host_start: map.outer_start,
                    size: map.size,
                })),
                (None, Namespace::Rootless) => Ok(None),
                (None, _) => Err(unsupported(
                    "Podman is given no range of ids for the person, so root inside would be root on the machine: leave [portal.instances] map at required",
                )),
            };
        }
        match facts.namespace {
            Namespace::None => Err(unsupported(
                "Docker maps no ids for one container, and this engine has neither userns-remap nor rootless mode, so root inside would be root on the machine: turn one on, or use Podman",
            )),
            Namespace::Remapped | Namespace::Rootless => {
                if request.id_map.is_some() {
                    tracing::warn!(
                        "non-default: Docker gives every person the same range of ids outside; only Podman and Kubernetes give each their own"
                    );
                }
                Ok(None)
            }
        }
    }

    fn get_opt(&self, path: &str, query: &[(&str, &str)]) -> Result<Option<Value>, ApiError> {
        let reply = self.api.get(path, query)?;
        if reply.status == 404 {
            return Ok(None);
        }
        reply.accept(&[200])?.json().map(Some)
    }

    fn inspect(&self, container: &str) -> Result<Option<Value>, ProviderError> {
        self.get_opt(&self.v(&format!("/containers/{container}/json")), &[])
            .map_err(|error| engine("inspecting the instance", &error))
    }

    /// Refuses a container that is not this portal's, or not this person's.
    fn ours(&self, found: &Value, key: &str, slot: u32) -> Result<(), ProviderError> {
        let labels = found.pointer("/Config/Labels").unwrap_or(&Value::Null);
        let slot = slot.to_string();
        let same = text(labels, PORTAL_LABEL) == Some(self.portal.as_str())
            && text(labels, SLOT_LABEL) == Some(slot.as_str())
            && text(labels, PERSON_LABEL) == Some(key);
        if same {
            Ok(())
        } else {
            Err(bad_value(
                "a container of that name exists that this portal did not make for this person",
            ))
        }
    }

    fn running(found: &Value) -> bool {
        found.pointer("/State/Running").and_then(Value::as_bool) == Some(true)
    }

    fn state_of(found: &Value) -> State {
        let state = found.get("State").unwrap_or(&Value::Null);
        let code = state
            .get("ExitCode")
            .and_then(Value::as_i64)
            .and_then(|code| i32::try_from(code).ok());
        if state.get("Restarting").and_then(Value::as_bool) == Some(true) {
            return State::Starting;
        }
        state_named(text(state, "Status").unwrap_or(""), code)
    }

    /// Where the host of `found` is reached.
    fn link_of(&self, found: &Value, container: &str) -> Result<Link, ProviderError> {
        if self.network.is_empty() {
            let key = format!("/NetworkSettings/Ports/{}~1tcp", self.link_port);
            let port = found
                .pointer(&key)
                .and_then(|bound| bound.get(0))
                .and_then(|bound| text(bound, "HostPort"))
                .and_then(|port| port.parse::<u16>().ok())
                .ok_or_else(|| unavailable("the engine published no port for the host"))?;
            Ok(Link::Tcp {
                address: String::from("127.0.0.1"),
                port,
            })
        } else {
            Ok(Link::Tcp {
                address: container.to_owned(),
                port: self.link_port,
            })
        }
    }

    /// The key the instance holds, read back from its file.
    fn key_in(&self, container: &str) -> Option<String> {
        let path = format!("{RUN_DIR}/{KEY_FILE}");
        let reply = self
            .api
            .get(
                &self.v(&format!("/containers/{container}/archive")),
                &[("path", &path)],
            )
            .ok()?;
        (reply.status == 200)
            .then(|| first_file(&reply.body))
            .flatten()
    }

    fn remove_container(&self, container: &str, grace: u32) -> Result<(), ProviderError> {
        let patient = self
            .api
            .with_timeout(Duration::from_secs(60 + u64::from(grace)));
        let grace_text = grace.to_string();
        patient
            .post(
                &self.v(&format!("/containers/{container}/stop")),
                &[("t", &grace_text)],
            )
            .and_then(|reply| reply.accept(&[204, 304, 404]))
            .map_err(|error| engine("stopping the instance", &error))?;
        patient
            .delete(
                &self.v(&format!("/containers/{container}")),
                &[("v", "true"), ("force", "true")],
            )
            .and_then(|reply| reply.accept(&[204, 404]))
            .map(drop)
            .map_err(|error| engine("removing the instance", &error))
    }

    fn volume_exists(&self, volume: &str) -> Result<bool, ProviderError> {
        self.get_opt(&self.v(&format!("/volumes/{volume}")), &[])
            .map(|found| found.is_some())
            .map_err(|error| engine("asking after the person's volume", &error))
    }

    fn ensure_volume(&self, spec: &Spec<'_>, volume: &str) -> Result<(), ProviderError> {
        if self.volume_exists(volume)? {
            return Ok(());
        }
        self.api
            .post_json(
                &self.v("/volumes/create"),
                &[],
                &json!({"Name": volume, "Labels": spec.labels()}),
            )
            .and_then(|reply| reply.accept(&[200, 201]))
            .map(drop)
            .map_err(|error| engine("making the person's volume", &error))
    }

    fn ensure_image(&self) -> Result<(), ProviderError> {
        let present = self
            .get_opt(&self.v(&format!("/images/{}/json", self.image)), &[])
            .map_err(|error| engine("asking after the image", &error))?
            .is_some();
        match (self.pull, present) {
            (Pull::Never, false) => {
                return Err(unavailable(format!(
                    "the image {} is not on the engine and pull is never",
                    self.image
                )));
            }
            (Pull::Missing | Pull::Never, true) => return Ok(()),
            _ => {}
        }
        let (name, tag) = match self.image.split_once('@') {
            Some(_) => (self.image.as_str(), None),
            None => match self.image.rsplit_once(':') {
                Some((name, tag)) if !tag.contains('/') => (name, Some(tag)),
                _ => (self.image.as_str(), None),
            },
        };
        let mut query = vec![("fromImage", name)];
        if let Some(tag) = tag {
            query.push(("tag", tag));
        }
        let reply = self
            .pull_api
            .post(&self.v("/images/create"), &query)
            .and_then(|reply| reply.accept(&[200]))
            .map_err(|error| engine("pulling the image", &error))?;
        // A pull that fails after it began is a 200 whose last line says so.
        for line in String::from_utf8_lossy(&reply.body).lines() {
            if let Ok(value) = serde_json::from_str::<Value>(line)
                && let Some(why) = text(&value, "error")
            {
                return Err(unavailable(format!("pulling {}: {why}", self.image)));
            }
        }
        Ok(())
    }

    fn create(&self, facts: Facts, spec: &Spec<'_>, name: &str) -> Result<String, ProviderError> {
        let reply = if facts.podman && spec.mapping.is_some() {
            self.api.post_json(
                &format!("/{LIBPOD_VERSION}/libpod/containers/create"),
                &[],
                &spec.libpod_create(),
            )
        } else {
            self.api.post_json(
                &self.v("/containers/create"),
                &[("name", name)],
                &spec.compat_create(),
            )
        }
        .and_then(|reply| reply.accept(&[200, 201]))
        .and_then(|reply| reply.json())
        .map_err(|error| engine("making the instance", &error))?;
        text(&reply, "Id")
            .map(str::to_owned)
            .ok_or_else(|| internal("the engine made the instance and named no id"))
    }

    fn listed_state(entry: &Value) -> State {
        state_named(text(entry, "State").unwrap_or(""), None)
    }
}

impl InstanceController for Docker {
    fn describe(&self) -> Result<ControllerInfo, ProviderError> {
        self.ready()?;
        let mut maps = Maps::default();
        maps.root = true;
        // Docker maps ids once for the whole daemon; Podman for each container; an engine not yet asked may be either.
        maps.per_person = self.wanted != Wanted::Docker;
        maps.daemon_wide = self.wanted != Wanted::Podman;
        let title = match self.wanted {
            Wanted::Auto => "Docker or Podman",
            Wanted::Docker => "Docker",
            Wanted::Podman => "Podman",
        };
        let mut info = ControllerInfo::new(
            title,
            vec![Storage::Persistent, Storage::Instance],
            vec![LinkKind::Tcp],
        );
        info.maps = maps;
        info.detail = Some(String::from(
            "Runs each person's host in a container of its own, with their home in a volume of the engine or in the container alone. Docker gives every person the same range of ids outside and needs userns-remap or rootless mode; Podman gives each their own.",
        ));
        Ok(info)
    }

    fn start(&self, request: Start, _reach: &dyn HostReach) -> Result<Started, ProviderError> {
        self.ready()?;
        let person = &request.person;
        if !valid_name(&person.name) {
            return Err(bad_value(
                "the person's name is not one a container can carry: letters, digits, `_`, `.` and `-`",
            ));
        }
        let secret = request.secret.as_ref().ok_or_else(|| {
            bad_value("a container is reached over a TCP link, which needs the key in the start")
        })?;
        if secret.hex.len() != 64 || !secret.hex.chars().all(|c| c.is_ascii_hexdigit()) {
            return Err(bad_value("the link's key is not 64 hexadecimal digits"));
        }
        let facts = self.facts()?;
        let mapping = self.mapping(facts, &request)?;
        let names = self.names(person.slot);
        let container = names.container();

        // An instance that already runs with this key is left where it is; any other is made again, since everything the person
        // keeps is in storage.
        if let Some(found) = self.inspect(&container)? {
            self.ours(&found, &person.key, person.slot)?;
            if Self::running(&found) && self.key_in(&container).as_deref() == Some(&secret.hex) {
                return Ok(Started::at(self.link_of(&found, &container)?));
            }
            self.remove_container(&container, 5)?;
        }
        self.ensure_image()?;
        let spec = Spec {
            image: &self.image,
            portal: &self.portal,
            person,
            storage: request.storage,
            storage_bytes: request.storage_bytes,
            instance_memory: self.instance_memory,
            limits: request.limits,
            idle_seconds: request.idle_seconds,
            link_port: self.link_port,
            network: &self.network,
            parent: self.parent.as_deref(),
            runtime: self.runtime.as_deref(),
            labels: &self.labels,
            mapping,
        };
        match request.storage {
            Storage::Persistent => self.ensure_volume(&spec, &names.volume())?,
            Storage::Instance => {}
            _ => return Err(unsupported("a storage mode this controller does not know")),
        }
        let id = self.create(facts, &spec, &container)?;
        let made = (|| {
            let archive = key_archive(&secret.hex, inner_id(person.rights))
                .map_err(|error| internal(format!("the key's archive: {error}")))?;
            self.api
                .put_tar(
                    &self.v(&format!("/containers/{id}/archive")),
                    &[("path", RUN_DIR)],
                    archive,
                )
                .and_then(|reply| reply.accept(&[200]))
                .map_err(|error| engine("putting the link's key in the instance", &error))?;
            self.api
                .post(&self.v(&format!("/containers/{id}/start")), &[])
                .and_then(|reply| reply.accept(&[204, 304]))
                .map_err(|error| engine("starting the instance", &error))?;
            let found = self
                .inspect(&container)?
                .ok_or_else(|| internal("the instance is gone as it started"))?;
            if !Self::running(&found) {
                return Err(unavailable(
                    "the instance ended as it started: read the container's log",
                ));
            }
            self.link_of(&found, &container)
        })();
        match made {
            Ok(link) => Ok(Started::at(link)),
            Err(error) => {
                // What a failed start made is removed; the person's volume stays.
                let _ = self.remove_container(&container, 0);
                Err(error)
            }
        }
    }

    fn stop(&self, request: Stop, _reach: &dyn HostReach) -> Result<(), ProviderError> {
        self.ready()?;
        let container = self.names(request.slot).container();
        let Some(found) = self.inspect(&container)? else {
            return Ok(());
        };
        self.ours(&found, &request.person_key, request.slot)?;
        self.remove_container(&container, request.grace_seconds)
    }

    fn status(&self, request: StatusOf, _reach: &dyn HostReach) -> Result<Status, ProviderError> {
        self.ready()?;
        let names = self.names(request.slot);
        let container = names.container();
        let Some(found) = self.inspect(&container)? else {
            let mut status = Status::of(State::Absent);
            status.storage = Some(StorageState::new(
                Storage::Persistent,
                self.volume_exists(&names.volume())?,
            ));
            return Ok(status);
        };
        self.ours(&found, &request.person_key, request.slot)?;
        let state = Self::state_of(&found);
        let mut status = Status::of(state);
        status.since_unix = found
            .pointer("/State/StartedAt")
            .and_then(Value::as_str)
            .and_then(parse_time);
        if state == State::Running {
            status.link = Some(self.link_of(&found, &container)?);
            status.secret = self.key_in(&container).map(LinkSecret::new);
        }
        let kind = match found
            .pointer("/Config/Labels")
            .and_then(|labels| text(labels, STORAGE_LABEL))
        {
            Some("instance") => Storage::Instance,
            _ => Storage::Persistent,
        };
        status.storage = Some(StorageState::new(
            kind,
            match kind {
                Storage::Instance => true,
                _ => self.volume_exists(&names.volume())?,
            },
        ));
        Ok(status)
    }

    fn list(&self, _reach: &dyn HostReach) -> Result<Vec<Listed>, ProviderError> {
        self.ready()?;
        let filters = json!({"label": [format!("{PORTAL_LABEL}={}", self.portal)]}).to_string();
        let containers = self
            .api
            .get(
                &self.v("/containers/json"),
                &[("all", "true"), ("filters", &filters)],
            )
            .and_then(|reply| reply.accept(&[200]))
            .and_then(|reply| reply.json())
            .map_err(|error| engine("listing the instances", &error))?;
        let volumes = self
            .api
            .get(&self.v("/volumes"), &[("filters", &filters)])
            .and_then(|reply| reply.accept(&[200]))
            .and_then(|reply| reply.json())
            .map_err(|error| engine("listing the volumes", &error))?;
        let who = |labels: &Value| -> Option<(String, String, u32)> {
            Some((
                text(labels, PERSON_LABEL)?.to_owned(),
                text(labels, NAME_LABEL)?.to_owned(),
                text(labels, SLOT_LABEL)?.parse().ok()?,
            ))
        };
        let mut listed = Vec::new();
        let mut held = Vec::new();
        for entry in containers.as_array().into_iter().flatten() {
            let labels = entry.get("Labels").unwrap_or(&Value::Null);
            let Some((key, name, slot)) = who(labels) else {
                continue;
            };
            let kind = match text(labels, STORAGE_LABEL) {
                Some("instance") => Storage::Instance,
                _ => Storage::Persistent,
            };
            held.push(slot);
            let mut storage = StorageState::new(kind, true);
            storage.bytes = None;
            listed.push(Listed::new(
                key,
                name,
                slot,
                Self::listed_state(entry),
                storage,
            ));
        }
        // A volume with no instance on it is the person's home, kept: listed as absent, so that it can be removed.
        for volume in volumes
            .get("Volumes")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            let labels = volume.get("Labels").unwrap_or(&Value::Null);
            let Some((key, name, slot)) = who(labels) else {
                continue;
            };
            if !held.contains(&slot) {
                listed.push(Listed::new(
                    key,
                    name,
                    slot,
                    State::Absent,
                    StorageState::new(Storage::Persistent, true),
                ));
            }
        }
        Ok(listed)
    }

    fn remove_storage(
        &self,
        request: RemoveStorage,
        _reach: &dyn HostReach,
    ) -> Result<(), ProviderError> {
        self.ready()?;
        let names = self.names(request.slot);
        let container = names.container();
        if let Some(found) = self.inspect(&container)? {
            self.ours(&found, &request.person_key, request.slot)?;
            if Self::running(&found) || Self::state_of(&found) == State::Starting {
                return Err(bad_value(
                    "the person's instance runs: stop it before its storage is removed",
                ));
            }
            // An instance that ended and is still there holds the volume.
            self.remove_container(&container, 0)?;
        }
        let volume = names.volume();
        let reply = self
            .api
            .delete(&self.v(&format!("/volumes/{volume}")), &[])
            .map_err(|error| engine("removing the person's volume", &error))?;
        match reply.status {
            204 => Ok(()),
            404 => Err(not_found("the person has no volume")),
            _ => reply
                .accept(&[204])
                .map(drop)
                .map_err(|error| engine("removing the person's volume", &error)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_time_the_engine_writes_is_read_and_its_zero_time_is_not() {
        assert_eq!(parse_time("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(
            parse_time("2026-11-30T10:20:30.123456789Z"),
            Some(1_796_034_030)
        );
        assert_eq!(parse_time("0001-01-01T00:00:00Z"), None);
        assert_eq!(parse_time("later"), None);
    }

    #[test]
    fn settings_that_cannot_be_used_are_said_by_describe_and_by_every_call() {
        let mut settings = DockerSettings::new("canoa@sha256:00");
        settings.pull = "sometimes".into();
        let docker = Docker::from(settings);
        assert!(
            docker
                .describe()
                .expect_err("refused")
                .to_string()
                .contains("pull")
        );
        assert!(docker.list(&canoa::reach::NoReach).is_err());
        type Change = fn(&mut DockerSettings);
        let cases: [(Change, &str); 5] = [
            (
                |s: &mut DockerSettings| s.image = "bad image".into(),
                "image",
            ),
            (|s: &mut DockerSettings| s.link_port = 0, "link_port"),
            (
                |s: &mut DockerSettings| s.engine = Some("lxc".into()),
                "engine",
            ),
            (
                |s: &mut DockerSettings| s.labels = vec!["canoa.dev/slot=1".into()],
                "labels",
            ),
            (
                |s: &mut DockerSettings| s.address = Some("tcp://x:1".into()),
                "alternatives",
            ),
        ];
        for (change, word) in cases {
            let mut settings = DockerSettings::new("canoa");
            settings.socket = Some("/var/run/docker.sock".into());
            change(&mut settings);
            let why = Docker::from(settings)
                .describe()
                .expect_err("refused")
                .to_string();
            assert!(why.contains(word), "{word}: {why}");
        }
    }
}
