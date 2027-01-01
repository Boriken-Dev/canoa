//! The `kubernetes` provider of the `instance_controller` kind: one person's host in one pod of a cluster, made and ended through the
//! cluster's API over HTTPS.
//!
//! The portal reaches the host at the pod's address, with a key only the portal and that pod hold (a secret mounted as a file), so
//! nothing here needs the portal and the pod to share a node, a file system or a namespace. Everything about a person is in the
//! cluster, found again by its name and its labels: a portal that starts again loses nothing.

use alloc::sync::Arc;
use canoa::policy::{Fact, Policy, Verdict};
use canoa::reach::HostReach;
use core::time::Duration;
use std::path::{Path, PathBuf};
use std::time::Instant;

use canoa::instance_controller::{
    ControllerInfo, InstanceController, Link, LinkKind, LinkSecret, Listed, Maps, RemoveStorage,
    Start, Started, State, Status, StatusOf, Stop, Storage, StorageState, bad_value, internal,
    not_found, unavailable, unsupported,
};
use coqui_acp_api::guatiao::library::ProviderError;
use coqui_acp_api::guatiao::{FromValue, Provider, Schema, ToValue};
use data_encoding::BASE64;
use serde_json::Value;

use crate::api::{Api, ApiError, Bearer, Endpoint};
use crate::docker::{image_is_a_name, parse_time};
use crate::kubeconfig;
use crate::pod::{KEY_ITEM, NAME_ANNOTATION, PERSON_ANNOTATION, PodSpec, PullPolicy, toleration};
use crate::spec::{Names, PORTAL_LABEL, SLOT_LABEL, STORAGE_LABEL, valid_name};

/// Where a pod finds the cluster it runs in.
const SERVICE_ACCOUNT: &str = "/var/run/secrets/kubernetes.io/serviceaccount";

/// What the controller asks of the cluster's API, as a `Role` in the people's namespace lists it: the resource and the verbs.
/// A `Role` that grants these and nothing more is enough, which the stand-in's tests hold the controller to.
pub const RBAC_RULES: &[(&str, &[&str])] = &[
    ("pods", &["get", "list", "create", "delete"]),
    ("secrets", &["get", "create", "delete"]),
    (
        "persistentvolumeclaims",
        &["get", "list", "create", "delete"],
    ),
];

fn default_namespace() -> String {
    String::from("canoa-people")
}

fn default_pull() -> String {
    String::from("missing")
}

fn default_portal_id() -> String {
    String::from("default")
}

const fn default_port() -> u64 {
    7870
}

const fn default_timeout() -> u64 {
    60
}

const fn default_start_seconds() -> u64 {
    180
}

/// What the `kubernetes` controller is configured with (`[portal.instances.settings]`). Where the cluster is comes from, in this
/// order: `kubeconfig`; else `api`; else the service account of the pod the portal runs in.
#[derive(ToValue, FromValue, Schema, Debug, Clone, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao, deny_unknown_fields)]
#[non_exhaustive]
pub struct KubernetesSettings {
    /// A kubeconfig file (an absolute path), in YAML block style or JSON, whose cluster, certificate authority and login are used.
    /// A login that runs a program (`exec`) is not carried out.
    pub kubeconfig: Option<String>,
    /// With `kubeconfig`: the context to use, when not the file's current one.
    pub context: Option<String>,
    /// The API server's address, `https://HOST:PORT`, when no kubeconfig names it. Plain `http` only on this computer.
    pub api: Option<String>,
    /// With `api`: the file whose certificates are the only ones the server is trusted by (the system's trust when unset).
    pub ca_file: Option<String>,
    /// With `api`: the environment variable that holds the bearer token. The token is never in a setting.
    pub token_env: Option<String>,
    /// With `api`: the file that holds the bearer token, read again for every request.
    pub token_file: Option<String>,
    /// The namespace the people's pods, secrets and claims are in.
    #[map(default = default_namespace())]
    pub namespace: String,
    /// The image of the person's host: a digest (`registry/canoa@sha256:...`) is what a portal should name.
    pub image: String,
    /// `never`, `missing` or `always`: when a node pulls the image.
    #[map(default = default_pull())]
    pub pull: String,
    /// A secret of the namespace the kubelet pulls the image with.
    pub pull_secret: Option<String>,
    /// The storage class of a person's claim; the cluster's default when unset.
    pub storage_class: Option<String>,
    /// The runtime class of the pods (a sandboxing runtime).
    pub runtime_class: Option<String>,
    /// Labels a node must have, as `KEY=VALUE`.
    #[map(default)]
    pub node_selector: Vec<String>,
    /// Taints the pods tolerate, as `KEY=VALUE:EFFECT` or `KEY:EFFECT`.
    #[map(default)]
    pub tolerations: Vec<String>,
    /// Labels added to everything made, as `KEY=VALUE`; the labels that start with `canoa.dev/` are the controller's.
    #[map(default)]
    pub labels: Vec<String>,
    /// The id of this portal, which marks what it made, so that two portals in one namespace never touch each other's.
    #[map(default = default_portal_id())]
    pub portal_id: String,
    /// The port the host listens on inside the pod.
    #[map(default = default_port())]
    pub link_port: u64,
    /// Keep an instance store in memory (an `emptyDir` of memory, as large as the storage size).
    #[map(default)]
    pub instance_memory: bool,
    /// How long a call to the API may take.
    #[map(default = default_timeout())]
    pub timeout_seconds: u64,
    /// How long a pod may take to run its host, pulling the image included.
    #[map(default = default_start_seconds())]
    pub start_seconds: u64,
}

impl KubernetesSettings {
    /// Settings that run `image` in the cluster the portal itself runs in.
    #[must_use]
    pub fn new(image: impl Into<String>) -> Self {
        Self {
            kubeconfig: None,
            context: None,
            api: None,
            ca_file: None,
            token_env: None,
            token_file: None,
            namespace: default_namespace(),
            image: image.into(),
            pull: default_pull(),
            pull_secret: None,
            storage_class: None,
            runtime_class: None,
            node_selector: Vec::new(),
            tolerations: Vec::new(),
            labels: Vec::new(),
            portal_id: default_portal_id(),
            link_port: default_port(),
            instance_memory: false,
            timeout_seconds: default_timeout(),
            start_seconds: default_start_seconds(),
        }
    }
}

/// A DNS label, as a namespace, a name and a label's value that must also be one.
fn dns_label(text: &str) -> bool {
    !text.is_empty()
        && text.len() <= 40
        && text.starts_with(|c: char| c.is_ascii_lowercase() || c.is_ascii_digit())
        && text.ends_with(|c: char| c.is_ascii_lowercase() || c.is_ascii_digit())
        && text
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

fn pairs(what: &str, each: &[String], reserved: bool) -> Result<Vec<(String, String)>, String> {
    each.iter()
        .map(|text| match text.split_once('=') {
            Some((key, value))
                if !key.is_empty() && (!reserved || !key.starts_with("canoa.dev/")) =>
            {
                Ok((key.to_owned(), value.to_owned()))
            }
            _ => Err(format!(
                "{what}: `{text}` is not KEY=VALUE{}",
                if reserved {
                    " with a key outside canoa.dev/"
                } else {
                    ""
                }
            )),
        })
        .collect()
}

/// What `policy` says of `fact` holding for the cluster's address: the refusal's words, or nothing (a report is logged).
fn judged(policy: &Policy, fact: Fact, value: bool, what: &str) -> Result<(), String> {
    match policy.judge(fact, value, what) {
        Verdict::Refused(why) => Err(why),
        Verdict::Reported(note) => {
            tracing::info!("non-default: {note}");
            Ok(())
        }
        _ => Ok(()),
    }
}

/// An API server's URL as where to connect and what every path is under.
fn server(text: &str, policy: &Policy) -> Result<(Endpoint, String), String> {
    let url = url::Url::parse(text.trim()).map_err(|_| format!("`{text}` is not an address"))?;
    let host = url
        .host_str()
        .ok_or_else(|| format!("`{text}` names no host"))?;
    if url.query().is_some() || url.fragment().is_some() {
        return Err(format!("`{text}`: no query or fragment in the address"));
    }
    if canoa::address::holds_login(&url) {
        judged(
            policy,
            Fact::AddressLogin,
            true,
            "the cluster's address holds a login: a token goes in token_env or token_file",
        )?;
    }
    let port = url
        .port_or_known_default()
        .ok_or_else(|| format!("`{text}` names no port"))?;
    let hostport = if host.contains(':') {
        format!("{host}:{port}").replacen(host, &format!("[{}]", host.trim_matches(['[', ']'])), 1)
    } else {
        format!("{host}:{port}")
    };
    let endpoint = match url.scheme() {
        "https" => Endpoint::Https(hostport),
        "http" => {
            let local = host.eq_ignore_ascii_case("localhost")
                || host
                    .trim_matches(['[', ']'])
                    .parse::<core::net::IpAddr>()
                    .is_ok_and(|address| address.is_loopback());
            if !local {
                judged(
                    policy,
                    Fact::KubernetesPlainHttp,
                    true,
                    "the cluster's address is plain http beyond this computer: its bearer token travels in the clear",
                )?;
            }
            Endpoint::Http(hostport)
        }
        other => return Err(format!("`{text}`: `{other}` is not http or https")),
    };
    Ok((endpoint, url.path().trim_end_matches('/').to_owned()))
}

/// A setting that is set to something.
fn named(value: &Option<String>) -> Option<&str> {
    value.as_deref().filter(|text| !text.is_empty())
}

/// How the API is reached, from the settings, as the policy in force allows.
fn connect(settings: &KubernetesSettings, timeout: Duration) -> Result<Api, String> {
    connect_under(settings, timeout, &canoa::policy::current())
}

fn connect_under(
    settings: &KubernetesSettings,
    timeout: Duration,
    policy: &Policy,
) -> Result<Api, String> {
    let mut verify_server = true;
    let (address, ca_pem, client, bearer) = if let Some(file) = named(&settings.kubeconfig) {
        if named(&settings.api).is_some()
            || named(&settings.ca_file).is_some()
            || named(&settings.token_env).is_some()
            || named(&settings.token_file).is_some()
        {
            return Err(String::from(
                "kubeconfig: it says where the cluster is and how to log in, so api, ca_file, token_env and token_file are not set with it",
            ));
        }
        if !Path::new(file).is_absolute() {
            return Err(String::from("kubeconfig: an absolute path"));
        }
        let found = kubeconfig::load(Path::new(file), named(&settings.context))?;
        verify_server = found.verify_server;
        if !verify_server {
            judged(
                policy,
                Fact::KubernetesVerifyServer,
                false,
                &format!(
                    "{file}: the cluster's certificate is not checked (insecure-skip-tls-verify)"
                ),
            )?;
        }
        (found.server, found.ca_pem, found.client, found.bearer)
    } else {
        if named(&settings.context).is_some() {
            return Err(String::from("context: needs kubeconfig"));
        }
        if let Some(api) = named(&settings.api) {
            let bearer = match (named(&settings.token_env), named(&settings.token_file)) {
                (Some(_), Some(_)) => {
                    return Err(String::from(
                        "token_env and token_file are alternatives: name one",
                    ));
                }
                (Some(name), None) => Some(Bearer::Env(name.to_owned())),
                (None, Some(file)) => {
                    if !Path::new(file).is_absolute() {
                        return Err(String::from("token_file: an absolute path"));
                    }
                    Some(Bearer::File(PathBuf::from(file)))
                }
                (None, None) => None,
            };
            let ca = match named(&settings.ca_file) {
                Some(file) => {
                    if !Path::new(file).is_absolute() {
                        return Err(String::from("ca_file: an absolute path"));
                    }
                    Some(
                        std::fs::read(file)
                            .map_err(|error| format!("ca_file: {file} cannot be read: {error}"))?,
                    )
                }
                None => None,
            };
            (api.to_owned(), ca, None, bearer)
        } else {
            if named(&settings.ca_file).is_some()
                || named(&settings.token_env).is_some()
                || named(&settings.token_file).is_some()
            {
                return Err(String::from("ca_file, token_env and token_file: need api"));
            }
            let host = std::env::var("KUBERNETES_SERVICE_HOST").unwrap_or_default();
            let port = std::env::var("KUBERNETES_SERVICE_PORT").unwrap_or_default();
            if host.is_empty() || port.is_empty() {
                return Err(String::from(
                    "this is not a pod of a cluster (KUBERNETES_SERVICE_HOST is not set): name kubeconfig or api",
                ));
            }
            let ca = std::fs::read(format!("{SERVICE_ACCOUNT}/ca.crt"))
                .map_err(|error| format!("the service account's ca.crt cannot be read: {error}"))?;
            let host = if host.contains(':') && !host.starts_with('[') {
                format!("[{host}]")
            } else {
                host
            };
            (
                format!("https://{host}:{port}"),
                Some(ca),
                None,
                Some(Bearer::File(PathBuf::from(format!(
                    "{SERVICE_ACCOUNT}/token"
                )))),
            )
        }
    };
    let (endpoint, base) = server(&address, policy)?;
    let mut api = Api::new(endpoint.clone(), timeout).with_base(&base);
    if matches!(endpoint, Endpoint::Https(_)) {
        let held = client.as_ref().map(|(chain, key)| (&chain[..], &key[..]));
        let network = if verify_server {
            crate::tls::network_of_pem(ca_pem.as_deref(), held)?
        } else {
            Some(alloc::sync::Arc::new(
                canoa::network::without_verification(held).map_err(|error| error.to_string())?,
            ))
        };
        if let Some(network) = network {
            api = api.with_network(network);
        }
    } else if client.is_some() {
        return Err(String::from("a client certificate needs an https address"));
    }
    if let Some(bearer) = bearer {
        api = api.with_bearer(bearer);
    }
    Ok(api)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Pull {
    Never,
    Missing,
    Always,
}

/// The `kubernetes` controller. It keeps nothing but what its settings say: everything about a person is in the cluster.
#[derive(Clone, Debug, Provider)]
#[provider(InstanceController, id = "kubernetes", config = KubernetesSettings, crate = ::coqui_acp_api::guatiao)]
pub struct Kubernetes {
    api: Option<Arc<Api>>,
    namespace: String,
    image: String,
    pull: Pull,
    pull_secret: Option<String>,
    storage_class: Option<String>,
    runtime_class: Option<String>,
    node_selector: Vec<(String, String)>,
    tolerations: Vec<Value>,
    labels: Vec<(String, String)>,
    portal: String,
    link_port: u16,
    instance_memory: bool,
    start: Duration,
    /// Why the settings cannot be used, said by every call.
    problem: Option<String>,
}

fn problem_of(settings: &KubernetesSettings) -> Result<(Pull, u16), String> {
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
    if !dns_label(&settings.namespace) {
        return Err(String::from(
            "namespace: lower-case letters, digits and `-`, as a namespace's name",
        ));
    }
    if !dns_label(&settings.portal_id) {
        return Err(String::from(
            "portal_id: lower-case letters, digits and `-`, beginning and ending with a letter or digit, at most 40",
        ));
    }
    for (name, value) in [
        ("pull_secret", &settings.pull_secret),
        ("storage_class", &settings.storage_class),
        ("runtime_class", &settings.runtime_class),
    ] {
        if let Some(value) = value
            && !value.is_empty()
            && !value
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '-' | '.'))
        {
            return Err(format!("{name}: a name, as the cluster writes one"));
        }
    }
    let port = u16::try_from(settings.link_port)
        .ok()
        .filter(|port| *port != 0)
        .ok_or_else(|| String::from("link_port: a port, 1 to 65535"))?;
    if settings.timeout_seconds == 0 || settings.start_seconds == 0 {
        return Err(String::from(
            "timeout_seconds and start_seconds: at least 1",
        ));
    }
    Ok((pull, port))
}

impl From<KubernetesSettings> for Kubernetes {
    fn from(settings: KubernetesSettings) -> Self {
        let call = Duration::from_secs(settings.timeout_seconds.max(1));
        let checked = problem_of(&settings);
        let (pull, port, mut problem) = match checked {
            Ok((pull, port)) => (pull, port, None),
            Err(why) => (Pull::Missing, 7870, Some(why)),
        };
        let mut selectors = Vec::new();
        let mut taints = Vec::new();
        let mut labels = Vec::new();
        match pairs("node_selector", &settings.node_selector, false) {
            Ok(found) => selectors = found,
            Err(why) => _ = problem.get_or_insert(why),
        }
        match pairs("labels", &settings.labels, true) {
            Ok(found) => labels = found,
            Err(why) => _ = problem.get_or_insert(why),
        }
        for each in &settings.tolerations {
            match toleration(each) {
                Ok(found) => taints.push(found),
                Err(why) => _ = problem.get_or_insert(format!("tolerations: {why}")),
            }
        }
        let api = if problem.is_none() {
            match connect(&settings, call) {
                Ok(api) => Some(Arc::new(api)),
                Err(why) => {
                    problem = Some(why);
                    None
                }
            }
        } else {
            None
        };
        Self {
            api,
            namespace: settings.namespace,
            image: settings.image,
            pull,
            pull_secret: settings.pull_secret.filter(|name| !name.is_empty()),
            storage_class: settings.storage_class.filter(|name| !name.is_empty()),
            runtime_class: settings.runtime_class.filter(|name| !name.is_empty()),
            node_selector: selectors,
            tolerations: taints,
            labels,
            portal: settings.portal_id,
            link_port: port,
            instance_memory: settings.instance_memory,
            start: Duration::from_secs(settings.start_seconds.max(1)),
            problem,
        }
    }
}

/// A call's failure as the kind says it: a cluster that cannot be reached, or that is out of room, is `GONE`; one that refuses is
/// its own words.
fn cluster(what: &str, error: &ApiError) -> ProviderError {
    let busy = error.is_unreachable()
        || matches!(error.status(), Some(429 | 502..=504))
        || matches!(error, ApiError::Status { status: 403, message } if message.contains("quota"));
    if busy {
        unavailable(format!("{what}: {error}"))
    } else {
        internal(format!("{what}: {error}"))
    }
}

fn text<'a>(value: &'a Value, pointer: &str) -> Option<&'a str> {
    value.pointer(pointer).and_then(Value::as_str)
}

/// A reason a container is waiting for that no amount of waiting mends.
const FATAL_WAITING: [&str; 6] = [
    "ErrImageNeverPull",
    "ErrImagePull",
    "ImagePullBackOff",
    "InvalidImageName",
    "CreateContainerConfigError",
    "CreateContainerError",
];

impl Kubernetes {
    fn ready(&self) -> Result<&Api, ProviderError> {
        if let Some(why) = &self.problem {
            return Err(bad_value(why));
        }
        self.api
            .as_deref()
            .ok_or_else(|| internal("the controller has no client"))
    }

    fn names(&self, slot: u32) -> Names {
        Names::new(&self.portal, slot)
    }

    fn path(&self, resource: &str) -> String {
        format!("/api/v1/namespaces/{}/{resource}", self.namespace)
    }

    fn get_opt(&self, path: &str, query: &[(&str, &str)]) -> Result<Option<Value>, ApiError> {
        let reply = self
            .api
            .as_deref()
            .ok_or_else(|| ApiError::Protocol(String::from("no client")))?
            .get(path, query)?;
        if reply.status == 404 {
            return Ok(None);
        }
        reply.accept(&[200])?.json().map(Some)
    }

    fn pod(&self, name: &str) -> Result<Option<Value>, ProviderError> {
        self.get_opt(&format!("{}/{name}", self.path("pods")), &[])
            .map_err(|error| cluster("asking after the instance", &error))
    }

    fn claim_exists(&self, name: &str) -> Result<bool, ProviderError> {
        self.get_opt(
            &format!("{}/{name}", self.path("persistentvolumeclaims")),
            &[],
        )
        .map(|found| found.is_some())
        .map_err(|error| cluster("asking after the person's claim", &error))
    }

    /// Refuses a pod that is not this portal's, or not this person's.
    fn ours(&self, found: &Value, key: &str, slot: u32) -> Result<(), ProviderError> {
        let slot = slot.to_string();
        let same = text(
            found,
            &format!("/metadata/labels/{}", pointer_key(PORTAL_LABEL)),
        ) == Some(self.portal.as_str())
            && text(
                found,
                &format!("/metadata/labels/{}", pointer_key(SLOT_LABEL)),
            ) == Some(slot.as_str())
            && text(
                found,
                &format!("/metadata/annotations/{}", pointer_key(PERSON_ANNOTATION)),
            ) == Some(key);
        if same {
            Ok(())
        } else {
            Err(bad_value(
                "a pod of that name exists that this portal did not make for this person",
            ))
        }
    }

    fn state_of(pod: &Value) -> State {
        if pod.pointer("/metadata/deletionTimestamp").is_some() {
            return State::Stopping;
        }
        let status = pod.get("status").unwrap_or(&Value::Null);
        let terminated = status
            .pointer("/containerStatuses/0/state/terminated/exitCode")
            .and_then(Value::as_i64)
            .and_then(|code| i32::try_from(code).ok());
        match text(status, "/phase").unwrap_or("") {
            "Pending" => State::Starting,
            "Running" => {
                if text(status, "/containerStatuses/0/state/waiting/reason")
                    == Some("CrashLoopBackOff")
                {
                    State::Starting
                } else {
                    State::Running
                }
            }
            "Succeeded" => State::Exited { code: Some(0) },
            "Failed" => State::Exited { code: terminated },
            "Unknown" => State::Failed,
            _ => State::Absent,
        }
    }

    /// Where the host of `pod` is reached.
    fn link_of(&self, pod: &Value) -> Result<Link, ProviderError> {
        let address = text(pod, "/status/podIP")
            .filter(|address| !address.is_empty())
            .ok_or_else(|| unavailable("the cluster has given the pod no address yet"))?;
        Ok(Link::Tcp {
            address: address.to_owned(),
            port: self.link_port,
        })
    }

    /// The key the pod holds, read back from its secret.
    fn key_in(&self, secret: &str) -> Option<String> {
        let found = self
            .get_opt(&format!("{}/{secret}", self.path("secrets")), &[])
            .ok()??;
        let data = found.pointer(&format!("/data/{KEY_ITEM}"))?.as_str()?;
        String::from_utf8(BASE64.decode(data.as_bytes()).ok()?).ok()
    }

    fn delete(
        &self,
        path: &str,
        query: &[(&str, &str)],
        what: &str,
    ) -> Result<bool, ProviderError> {
        let reply = self
            .ready()?
            .delete(path, query)
            .map_err(|error| cluster(what, &error))?;
        match reply.status {
            404 => Ok(false),
            _ => reply
                .accept(&[200, 202])
                .map(|_| true)
                .map_err(|error| cluster(what, &error)),
        }
    }

    /// Ends the pod and waits for its name to be free, then removes the key's secret. The person's claim stays.
    fn remove_pod(&self, name: &str, secret: &str, grace: u32) -> Result<(), ProviderError> {
        let grace_text = grace.to_string();
        self.delete(
            &format!("{}/{name}", self.path("pods")),
            &[("gracePeriodSeconds", &grace_text)],
            "ending the instance",
        )?;
        let deadline = Instant::now() + Duration::from_secs(u64::from(grace) + 30);
        while self.pod(name)?.is_some() {
            if Instant::now() >= deadline {
                return Err(unavailable("the instance is still ending"));
            }
            std::thread::sleep(Duration::from_millis(200));
        }
        self.delete(
            &format!("{}/{secret}", self.path("secrets")),
            &[],
            "removing the instance's key",
        )
        .map(drop)
    }

    /// Waits for the pod to run its host, and says why when it cannot.
    fn wait_running(&self, name: &str) -> Result<Value, ProviderError> {
        let deadline = Instant::now() + self.start;
        loop {
            let pod = self
                .pod(name)?
                .ok_or_else(|| internal("the instance is gone as it started"))?;
            let status = pod.get("status").unwrap_or(&Value::Null);
            let waiting = text(status, "/containerStatuses/0/state/waiting/reason");
            let message = text(status, "/containerStatuses/0/state/waiting/message");
            if let Some(reason) = waiting {
                if reason == "ErrImageNeverPull" {
                    return Err(unavailable(format!(
                        "the image {} is not on the node and pull is never",
                        self.image
                    )));
                }
                if FATAL_WAITING.contains(&reason) {
                    return Err(unavailable(format!(
                        "the image {} cannot be used: {reason}{}",
                        self.image,
                        message.map(|why| format!(": {why}")).unwrap_or_default()
                    )));
                }
                if reason == "CrashLoopBackOff" {
                    let code = status
                        .pointer("/containerStatuses/0/lastState/terminated/exitCode")
                        .and_then(Value::as_i64)
                        .map_or_else(String::new, |code| format!(" (exit {code})"));
                    return Err(unavailable(format!(
                        "the instance ended as it started{code}: read the pod's log"
                    )));
                }
            }
            match Self::state_of(&pod) {
                State::Running if text(&pod, "/status/podIP").is_some_and(|ip| !ip.is_empty()) => {
                    return Ok(pod);
                }
                State::Exited { .. } | State::Failed => {
                    return Err(unavailable(
                        "the instance ended as it started: read the pod's log",
                    ));
                }
                _ => {}
            }
            if Instant::now() >= deadline {
                let unscheduled = status
                    .get("conditions")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .find(|condition| text(condition, "/status") == Some("False"))
                    .and_then(|condition| text(condition, "/message"))
                    .map(|why| format!(": {why}"))
                    .unwrap_or_default();
                return Err(unavailable(format!(
                    "the instance did not run within {} seconds{unscheduled}",
                    self.start.as_secs()
                )));
            }
            std::thread::sleep(Duration::from_millis(200));
        }
    }

    fn ensure_claim(&self, spec: &PodSpec<'_>, name: &str) -> Result<(), ProviderError> {
        if self.claim_exists(name)? {
            return Ok(());
        }
        self.ready()?
            .post_json(&self.path("persistentvolumeclaims"), &[], &spec.claim())
            .and_then(|reply| reply.accept(&[200, 201, 202]))
            .map(drop)
            .map_err(|error| cluster("making the person's claim", &error))
    }
}

/// A key as a JSON pointer's segment.
fn pointer_key(key: &str) -> String {
    key.replace('~', "~0").replace('/', "~1")
}

impl InstanceController for Kubernetes {
    fn describe(&self) -> Result<ControllerInfo, ProviderError> {
        self.ready()?;
        let mut maps = Maps::default();
        // The kubelet gives each pod a range of its own and maps the pod's root to an id in it; the portal does not choose it.
        maps.root = true;
        let mut info = ControllerInfo::new(
            "Kubernetes",
            vec![Storage::Persistent, Storage::Instance],
            vec![LinkKind::Tcp],
        );
        info.maps = maps;
        info.detail = Some(String::from(
            "Runs each person's host in a pod of its own, with their home in a claim of the cluster or in the pod alone. Needs a cluster whose nodes run pods in a user namespace (hostUsers: false); a person's root is then an id outside that the kubelet chose.",
        ));
        Ok(info)
    }

    fn start(&self, request: Start, _reach: &dyn HostReach) -> Result<Started, ProviderError> {
        let api = self.ready()?;
        let person = &request.person;
        if !valid_name(&person.name) {
            return Err(bad_value(
                "the person's name is not one a pod can carry: letters, digits, `_`, `.` and `-`",
            ));
        }
        let secret = request.secret.as_ref().ok_or_else(|| {
            bad_value("a pod is reached over a TCP link, which needs the key in the start")
        })?;
        if secret.hex.len() != 64 || !secret.hex.chars().all(|c| c.is_ascii_hexdigit()) {
            return Err(bad_value("the link's key is not 64 hexadecimal digits"));
        }
        let names = self.names(person.slot);
        let (pod_name, secret_name, claim_name) =
            (names.container(), names.secret(), names.volume());

        // An instance that already runs with this key is left where it is; any other is made again, since everything the person
        // keeps is in storage.
        if let Some(found) = self.pod(&pod_name)? {
            self.ours(&found, &person.key, person.slot)?;
            if Self::state_of(&found) == State::Running
                && self.key_in(&secret_name).as_deref() == Some(&secret.hex)
            {
                return Ok(Started::at(self.link_of(&found)?));
            }
            self.remove_pod(&pod_name, &secret_name, 5)?;
        } else {
            // A key left by a pod that is gone is not one to keep.
            self.delete(
                &format!("{}/{secret_name}", self.path("secrets")),
                &[],
                "removing a stale key",
            )?;
        }
        let spec = PodSpec {
            image: &self.image,
            pull: match self.pull {
                Pull::Never => PullPolicy::Never,
                Pull::Missing => PullPolicy::IfNotPresent,
                Pull::Always => PullPolicy::Always,
            },
            portal: &self.portal,
            person,
            storage: request.storage,
            storage_bytes: request.storage_bytes,
            instance_memory: self.instance_memory,
            limits: request.limits,
            idle_seconds: request.idle_seconds,
            link_port: self.link_port,
            pull_secret: self.pull_secret.as_deref(),
            storage_class: self.storage_class.as_deref(),
            runtime_class: self.runtime_class.as_deref(),
            node_selector: &self.node_selector,
            tolerations: &self.tolerations,
            labels: &self.labels,
        };
        match request.storage {
            Storage::Persistent => self.ensure_claim(&spec, &claim_name)?,
            Storage::Instance => {}
            _ => return Err(unsupported("a storage mode this controller does not know")),
        }
        api.post_json(&self.path("secrets"), &[], &spec.secret(&secret.hex))
            .and_then(|reply| reply.accept(&[200, 201, 202]))
            .map_err(|error| cluster("putting the link's key in the cluster", &error))?;
        let made = (|| {
            let created = api
                .post_json(&self.path("pods"), &[], &spec.pod())
                .and_then(|reply| reply.accept(&[200, 201, 202]))
                .and_then(|reply| reply.json())
                .map_err(|error| cluster("making the instance", &error))?;
            // A cluster that does not know `hostUsers` drops it, and then root inside would be the node's root.
            if created.pointer("/spec/hostUsers") != Some(&Value::Bool(false)) {
                return Err(unsupported(
                    "the cluster did not keep hostUsers: false, so a person's root would be root on the node: the nodes need user namespaces (Kubernetes 1.30 or later, with containerd 2.0 or CRI-O 1.25)",
                ));
            }
            let running = self.wait_running(&pod_name)?;
            self.link_of(&running)
        })();
        match made {
            Ok(link) => Ok(Started::at(link)),
            Err(error) => {
                // What a failed start made is removed; the person's claim stays.
                let _ = self.remove_pod(&pod_name, &secret_name, 0);
                Err(error)
            }
        }
    }

    fn stop(&self, request: Stop, _reach: &dyn HostReach) -> Result<(), ProviderError> {
        self.ready()?;
        let names = self.names(request.slot);
        let (pod_name, secret_name) = (names.container(), names.secret());
        let Some(found) = self.pod(&pod_name)? else {
            // A pod already gone leaves its key to be removed.
            self.delete(
                &format!("{}/{secret_name}", self.path("secrets")),
                &[],
                "removing the instance's key",
            )?;
            return Ok(());
        };
        self.ours(&found, &request.person_key, request.slot)?;
        self.remove_pod(&pod_name, &secret_name, request.grace_seconds)
    }

    fn status(&self, request: StatusOf, _reach: &dyn HostReach) -> Result<Status, ProviderError> {
        self.ready()?;
        let names = self.names(request.slot);
        let pod_name = names.container();
        let Some(found) = self.pod(&pod_name)? else {
            let mut status = Status::of(State::Absent);
            status.storage = Some(StorageState::new(
                Storage::Persistent,
                self.claim_exists(&names.volume())?,
            ));
            return Ok(status);
        };
        self.ours(&found, &request.person_key, request.slot)?;
        let state = Self::state_of(&found);
        let mut status = Status::of(state);
        status.since_unix = text(&found, "/status/startTime").and_then(parse_time);
        if state == State::Running {
            status.link = Some(self.link_of(&found)?);
            status.secret = self.key_in(&names.secret()).map(LinkSecret::new);
        }
        let kind = match text(
            &found,
            &format!("/metadata/labels/{}", pointer_key(STORAGE_LABEL)),
        ) {
            Some("instance") => Storage::Instance,
            _ => Storage::Persistent,
        };
        status.storage = Some(StorageState::new(
            kind,
            match kind {
                Storage::Instance => true,
                _ => self.claim_exists(&names.volume())?,
            },
        ));
        Ok(status)
    }

    fn list(&self, _reach: &dyn HostReach) -> Result<Vec<Listed>, ProviderError> {
        let api = self.ready()?;
        let selector = format!("{PORTAL_LABEL}={}", self.portal);
        let query = [("labelSelector", selector.as_str())];
        let read = |resource: &str, what: &str| {
            api.get(&self.path(resource), &query)
                .and_then(|reply| reply.accept(&[200]))
                .and_then(|reply| reply.json())
                .map_err(|error| cluster(what, &error))
        };
        let pods = read("pods", "listing the instances")?;
        let claims = read("persistentvolumeclaims", "listing the claims")?;
        let who = |item: &Value| -> Option<(String, String, u32)> {
            let slot = text(
                item,
                &format!("/metadata/labels/{}", pointer_key(SLOT_LABEL)),
            )?
            .parse()
            .ok()?;
            Some((
                text(
                    item,
                    &format!("/metadata/annotations/{}", pointer_key(PERSON_ANNOTATION)),
                )?
                .to_owned(),
                text(
                    item,
                    &format!("/metadata/annotations/{}", pointer_key(NAME_ANNOTATION)),
                )?
                .to_owned(),
                slot,
            ))
        };
        let mut listed = Vec::new();
        let mut held = Vec::new();
        for pod in pods
            .get("items")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            let Some((key, name, slot)) = who(pod) else {
                continue;
            };
            let kind = match text(
                pod,
                &format!("/metadata/labels/{}", pointer_key(STORAGE_LABEL)),
            ) {
                Some("instance") => Storage::Instance,
                _ => Storage::Persistent,
            };
            held.push(slot);
            listed.push(Listed::new(
                key,
                name,
                slot,
                Self::state_of(pod),
                StorageState::new(kind, true),
            ));
        }
        // A claim with no pod on it is the person's home, kept: listed as absent, so that it can be removed.
        for claim in claims
            .get("items")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            let Some((key, name, slot)) = who(claim) else {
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
        let pod_name = names.container();
        if let Some(found) = self.pod(&pod_name)? {
            self.ours(&found, &request.person_key, request.slot)?;
            if matches!(
                Self::state_of(&found),
                State::Running | State::Starting | State::Stopping
            ) {
                return Err(bad_value(
                    "the person's instance runs: stop it before its storage is removed",
                ));
            }
            // An instance that ended and is still there holds the claim.
            self.remove_pod(&pod_name, &names.secret(), 0)?;
        }
        let claim = names.volume();
        if self.delete(
            &format!("{}/{claim}", self.path("persistentvolumeclaims")),
            &[],
            "removing the person's claim",
        )? {
            Ok(())
        } else {
            Err(not_found("the person has no claim"))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `server` under the shipped policy.
    fn server(text: &str) -> Result<(Endpoint, String), String> {
        super::server(text, &Policy::shipped())
    }

    const INSECURE_KUBECONFIG: &str = "current-context: c
contexts:
- name: c
  context:
    cluster: k
    user: u
clusters:
- name: k
  cluster:
    server: https://10.0.0.1:6443
    insecure-skip-tls-verify: true
users:
- name: u
  user:
    token: t
";

    fn insecure_kubeconfig(name: &str) -> (KubernetesSettings, std::path::PathBuf) {
        let folder = std::env::temp_dir().join(format!("canoa-kube-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&folder).expect("folder");
        let file = folder.join("config");
        std::fs::write(&file, INSECURE_KUBECONFIG).expect("write");
        let mut settings = KubernetesSettings::new("canoa");
        settings.kubeconfig = Some(file.to_string_lossy().into_owned());
        (settings, folder)
    }

    #[test]
    fn the_shipped_policy_refuses_a_kubeconfig_that_asks_for_no_certificate_check_and_names_its_rule()
     {
        let (settings, folder) = insecure_kubeconfig("refused");
        let why = connect_under(&settings, Duration::from_secs(1), &Policy::shipped())
            .expect_err("refused");
        for part in ["policy default", "kubernetes.verify_server"] {
            assert!(why.contains(part), "{why}");
        }
        std::fs::remove_dir_all(folder).expect("cleanup");
    }

    #[test]
    fn a_policy_that_does_not_refuse_it_carries_the_kubeconfig_out() {
        let (settings, folder) = insecure_kubeconfig("carried");
        let policy = Policy::shipped().without(Fact::KubernetesVerifyServer);
        connect_under(&settings, Duration::from_secs(1), &policy).expect("carried out");
        std::fs::remove_dir_all(folder).expect("cleanup");
    }

    #[test]
    fn plain_http_beyond_this_computer_and_a_login_in_the_address_follow_the_policy() {
        let shipped = Policy::shipped();
        for refused in ["http://10.0.0.1:8080", "https://u:p@x:1"] {
            let why = super::server(refused, &shipped).expect_err(refused);
            assert!(why.contains("policy default"), "{why}");
        }
        let lets = Policy::shipped()
            .without(Fact::KubernetesPlainHttp)
            .without(Fact::AddressLogin);
        for allowed in ["http://10.0.0.1:8080", "https://u:p@x:1"] {
            assert!(super::server(allowed, &lets).is_ok(), "{allowed}");
        }
        // A query is no judgement: it cannot be a path prefix.
        assert!(super::server("https://x:1/?a=1", &lets).is_err());
    }

    #[test]
    fn a_server_is_an_endpoint_and_a_path_and_plain_http_stays_on_this_computer() {
        assert_eq!(
            server("https://10.0.0.1:6443"),
            Ok((
                Endpoint::Https(String::from("10.0.0.1:6443")),
                String::new()
            ))
        );
        assert_eq!(
            server("https://rancher.example/k8s/clusters/c-1/"),
            Ok((
                Endpoint::Https(String::from("rancher.example:443")),
                String::from("/k8s/clusters/c-1")
            ))
        );
        assert!(matches!(
            server("http://127.0.0.1:8001"),
            Ok((Endpoint::Http(_), _))
        ));
        assert!(server("http://10.0.0.1:8080").is_err());
        assert!(server("ftp://x").is_err());
        assert!(server("https://u:p@x:1").is_err());
        assert!(matches!(
            server("https://[fd00::1]:443"),
            Ok((Endpoint::Https(address), _)) if address == "[fd00::1]:443"
        ));
    }

    #[test]
    fn settings_that_cannot_be_used_are_said_by_describe_and_by_every_call() {
        type Change = fn(&mut KubernetesSettings);
        let cases: [(Change, &str); 11] = [
            (|s| s.pull = "sometimes".into(), "pull"),
            (|s| s.image = "bad image".into(), "image"),
            (|s| s.namespace = "Not_A_Namespace".into(), "namespace"),
            (|s| s.portal_id = "Lab".into(), "portal_id"),
            (|s| s.link_port = 0, "link_port"),
            (|s| s.start_seconds = 0, "start_seconds"),
            (|s| s.node_selector = vec!["nokey".into()], "node_selector"),
            (|s| s.labels = vec!["canoa.dev/slot=1".into()], "labels"),
            (|s| s.tolerations = vec!["gpu".into()], "tolerations"),
            (|s| s.context = Some("x".into()), "context"),
            (
                |s| {
                    s.kubeconfig = Some("/kube/config".into());
                    s.api = Some("https://x:1".into());
                },
                "kubeconfig",
            ),
        ];
        for (change, word) in cases {
            let mut settings = KubernetesSettings::new("canoa");
            settings.api = Some(String::from("https://10.0.0.1:6443"));
            change(&mut settings);
            let controller = Kubernetes::from(settings);
            let why = controller.describe().expect_err("refused").to_string();
            assert!(why.contains(word), "{word}: {why}");
            assert!(controller.list(&canoa::reach::NoReach).is_err());
        }
    }

    #[test]
    fn a_pod_outside_a_cluster_with_no_address_says_where_to_name_one() {
        if std::env::var_os("KUBERNETES_SERVICE_HOST").is_some() {
            return;
        }
        let why = Kubernetes::from(KubernetesSettings::new("canoa"))
            .describe()
            .expect_err("refused")
            .to_string();
        assert!(why.contains("kubeconfig or api"), "{why}");
    }

    #[test]
    fn a_pods_state_is_read_from_its_phase_and_its_container() {
        use serde_json::json;
        let pod = |phase: &str, extra: Value| {
            let mut status = json!({"phase": phase});
            if let (Some(status), Some(extra)) = (status.as_object_mut(), extra.as_object()) {
                status.extend(extra.clone());
            }
            json!({"status": status})
        };
        assert_eq!(
            Kubernetes::state_of(&pod("Pending", json!({}))),
            State::Starting
        );
        assert_eq!(
            Kubernetes::state_of(&pod("Running", json!({}))),
            State::Running
        );
        assert_eq!(
            Kubernetes::state_of(&pod(
                "Running",
                json!({"containerStatuses": [{"state": {"waiting": {"reason": "CrashLoopBackOff"}}}]})
            )),
            State::Starting
        );
        assert_eq!(
            Kubernetes::state_of(&pod("Succeeded", json!({}))),
            State::Exited { code: Some(0) }
        );
        assert_eq!(
            Kubernetes::state_of(&pod(
                "Failed",
                json!({"containerStatuses": [{"state": {"terminated": {"exitCode": 75}}}]})
            )),
            State::Exited { code: Some(75) }
        );
        assert_eq!(
            Kubernetes::state_of(
                &json!({"metadata": {"deletionTimestamp": "x"}, "status": {"phase": "Running"}})
            ),
            State::Stopping
        );
    }
}
