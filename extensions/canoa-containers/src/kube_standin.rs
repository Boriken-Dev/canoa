//! A Kubernetes cluster's API on loopback for tests: it answers the calls the `kubernetes` controller makes the way a cluster does for
//! pods, secrets and claims, keeps what is made, and records every request with the token it came with, so that a test reads exactly
//! what the controller asked for. It runs nothing: a pod "runs" as a record, and a test ends one by hand. It speaks TLS when it is
//! made with certificates ([`Pki`]), and can hold the controller to the `Role` it is told, as a cluster's authorizer does.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "a test names what it uses from std"
)]

use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpListener};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use rcgen::{
    BasicConstraints, CertificateParams, CertifiedIssuer, DnType, ExtendedKeyUsagePurpose, IsCa,
    KeyPair, KeyUsagePurpose, SanType,
};
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};
use rustls::server::WebPkiClientVerifier;
use rustls::{RootCertStore, ServerConfig, ServerConnection, StreamOwned};
use serde_json::{Value, json};

use crate::standin::{Request, lock, read_request, respond};

/// A certificate authority, and a server certificate for `127.0.0.1` and a client certificate it signed.
pub struct Pki {
    ca_der: CertificateDer<'static>,
    ca_pem: String,
    server_chain: Vec<CertificateDer<'static>>,
    server_key: Vec<u8>,
    client_chain_pem: String,
    client_key_pem: String,
}

impl core::fmt::Debug for Pki {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Pki").finish_non_exhaustive()
    }
}

impl Default for Pki {
    fn default() -> Self {
        Self::new()
    }
}

impl Pki {
    /// A new authority and what it signed.
    ///
    /// # Panics
    ///
    /// When a certificate cannot be made.
    #[must_use]
    pub fn new() -> Self {
        let mut params = CertificateParams::new(Vec::<String>::new()).expect("params");
        params
            .distinguished_name
            .push(DnType::CommonName, "canoa stand-in authority");
        params.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
        params.key_usages = vec![KeyUsagePurpose::KeyCertSign, KeyUsagePurpose::CrlSign];
        let ca =
            CertifiedIssuer::self_signed(params, KeyPair::generate().expect("key")).expect("ca");
        let ca_der = ca.as_ref().der().clone();
        let ca_pem = ca.as_ref().pem();

        let mut params = CertificateParams::new(Vec::<String>::new()).expect("params");
        params
            .distinguished_name
            .push(DnType::CommonName, "canoa stand-in server");
        params.subject_alt_names = vec![SanType::IpAddress(IpAddr::V4(Ipv4Addr::LOCALHOST))];
        params.extended_key_usages = vec![ExtendedKeyUsagePurpose::ServerAuth];
        let key = KeyPair::generate().expect("key");
        let server = params.signed_by(&key, &ca).expect("signs");

        let mut params = CertificateParams::new(Vec::<String>::new()).expect("params");
        params
            .distinguished_name
            .push(DnType::CommonName, "canoa stand-in client");
        params.extended_key_usages = vec![ExtendedKeyUsagePurpose::ClientAuth];
        params.key_usages = vec![KeyUsagePurpose::DigitalSignature];
        let client_key = KeyPair::generate().expect("key");
        let client = params.signed_by(&client_key, &ca).expect("signs");
        Self {
            server_chain: vec![server.der().clone(), ca_der.clone()],
            server_key: key.serialize_der(),
            client_chain_pem: format!("{}{ca_pem}", client.pem()),
            client_key_pem: client_key.serialize_pem(),
            ca_der,
            ca_pem,
        }
    }

    /// The authority's certificate, which a client trusts the server by.
    #[must_use]
    pub fn ca_pem(&self) -> &str {
        &self.ca_pem
    }

    /// The client certificate chain and its key, both PEM.
    #[must_use]
    pub fn client(&self) -> (&str, &str) {
        (&self.client_chain_pem, &self.client_key_pem)
    }
}

/// One request the cluster was sent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KubeRecorded {
    /// The method.
    pub method: String,
    /// The path, whole.
    pub path: String,
    /// The query, decoded, as `key=value` joined by `&`.
    pub query: String,
    /// The body as it arrived.
    pub body: Vec<u8>,
    /// The `Authorization` header, as it came.
    pub authorization: Option<String>,
    /// Whether the connection presented a client certificate (always `false` without TLS).
    pub client_certificate: bool,
}

impl KubeRecorded {
    /// The body as JSON, when it is.
    #[must_use]
    pub fn json(&self) -> Option<Value> {
        serde_json::from_slice(&self.body).ok()
    }
}

#[derive(Debug, Default)]
struct Inner {
    pods: BTreeMap<String, Value>,
    secrets: BTreeMap<String, Value>,
    claims: BTreeMap<String, Value>,
    requests: Vec<KubeRecorded>,
    failures: Vec<(String, String, u16)>,
    token: Option<String>,
    role: Option<Vec<(String, Vec<String>)>>,
    pending: bool,
    waiting: Option<(String, String)>,
    drop_host_users: bool,
    next: u64,
}

/// A cluster's API on loopback, stopped when it is dropped.
pub struct KubeStandin {
    address: SocketAddr,
    secure: bool,
    state: Arc<Mutex<Inner>>,
    stop: Arc<AtomicBool>,
    accept: Option<JoinHandle<()>>,
}

impl core::fmt::Debug for KubeStandin {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("KubeStandin")
            .field("address", &self.address)
            .finish_non_exhaustive()
    }
}

impl Default for KubeStandin {
    fn default() -> Self {
        Self::new()
    }
}

impl KubeStandin {
    /// A cluster API in plain HTTP, as `kubectl proxy` serves it.
    ///
    /// # Panics
    ///
    /// When loopback cannot be bound.
    #[must_use]
    pub fn new() -> Self {
        Self::start(None)
    }

    /// A cluster API over TLS with `pki`'s server certificate; with `client_certificates` it refuses a client that presents none
    /// the authority signed.
    ///
    /// # Panics
    ///
    /// When loopback cannot be bound.
    #[must_use]
    pub fn secure(pki: &Pki, client_certificates: bool) -> Self {
        #[allow(
            deprecated,
            reason = "rustls deprecates the ring provider from 0.23.48; Canoa stays on it"
        )]
        let provider = Arc::new(rustls::crypto::ring::default_provider());
        let builder = ServerConfig::builder_with_provider(Arc::clone(&provider))
            .with_safe_default_protocol_versions()
            .expect("versions");
        let builder = if client_certificates {
            let mut roots = RootCertStore::empty();
            roots.add(pki.ca_der.clone()).expect("root");
            builder.with_client_cert_verifier(
                WebPkiClientVerifier::builder_with_provider(Arc::new(roots), provider)
                    .build()
                    .expect("verifier"),
            )
        } else {
            builder.with_no_client_auth()
        };
        let config = builder
            .with_single_cert(
                pki.server_chain.clone(),
                PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(pki.server_key.clone())),
            )
            .expect("certificate");
        Self::start(Some(Arc::new(config)))
    }

    fn start(tls: Option<Arc<ServerConfig>>) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("loopback binds");
        listener.set_nonblocking(true).expect("non-blocking");
        let address = listener.local_addr().expect("address");
        let state = Arc::new(Mutex::new(Inner::default()));
        let stop = Arc::new(AtomicBool::new(false));
        let secure = tls.is_some();
        let accept = {
            let (state, stop) = (Arc::clone(&state), Arc::clone(&stop));
            thread::spawn(move || {
                while !stop.load(Ordering::SeqCst) {
                    if let Ok((stream, _)) = listener.accept() {
                        let state = Arc::clone(&state);
                        let tls = tls.clone();
                        thread::spawn(move || {
                            if stream.set_nonblocking(false).is_err()
                                || stream
                                    .set_read_timeout(Some(Duration::from_secs(5)))
                                    .is_err()
                            {
                                return;
                            }
                            match tls {
                                None => serve(stream, false, &state),
                                Some(config) => {
                                    let Ok(connection) = ServerConnection::new(config) else {
                                        return;
                                    };
                                    let mut stream = StreamOwned::new(connection, stream);
                                    // The handshake runs on the first read; the client certificate is known after it.
                                    let Some(request) = read_request(&mut stream) else {
                                        return;
                                    };
                                    let certified = stream
                                        .conn
                                        .peer_certificates()
                                        .is_some_and(|chain| !chain.is_empty());
                                    answer(&mut stream, &request, certified, &state);
                                    stream.conn.send_close_notify();
                                    let _ = stream.flush();
                                }
                            }
                        });
                    } else {
                        thread::sleep(Duration::from_millis(5));
                    }
                }
            })
        };
        Self {
            address,
            secure,
            state,
            stop,
            accept: Some(accept),
        }
    }

    /// The API's address, which the controller's `api` names.
    #[must_use]
    pub fn url(&self) -> String {
        format!(
            "{}://{}",
            if self.secure { "https" } else { "http" },
            self.address
        )
    }

    /// Answers `401` to every request that does not carry `Bearer token`.
    pub fn require_token(&self, token: &str) {
        lock(&self.state).token = Some(token.to_owned());
    }

    /// Answers `403` to every request the `Role` lists no rule for: each rule is a resource and its verbs, as
    /// [`RBAC_RULES`](crate::RBAC_RULES) gives them.
    pub fn role(&self, rules: &[(&str, &[&str])]) {
        lock(&self.state).role = Some(
            rules
                .iter()
                .map(|(resource, verbs)| {
                    (
                        (*resource).to_owned(),
                        verbs.iter().map(|verb| (*verb).to_owned()).collect(),
                    )
                })
                .collect(),
        );
    }

    /// Keeps every pod `Pending`, as one that cannot be scheduled.
    pub fn stay_pending(&self) {
        lock(&self.state).pending = true;
    }

    /// Makes every pod wait with this reason and message, as a kubelet that cannot start its container does.
    pub fn waiting(&self, reason: &str, message: &str) {
        lock(&self.state).waiting = Some((reason.to_owned(), message.to_owned()));
    }

    /// Makes the API drop `hostUsers` from the pods it keeps, as one that does not know the field does.
    pub fn drop_host_users(&self) {
        lock(&self.state).drop_host_users = true;
    }

    /// The host's own exit: the pod `name` ends with `code` (`Succeeded` for 0), and stays.
    pub fn exit(&self, name: &str, code: i32) {
        if let Some(pod) = lock(&self.state).pods.get_mut(name) {
            let phase = if code == 0 { "Succeeded" } else { "Failed" };
            pod["status"] = json!({
                "phase": phase,
                "podIP": pod.pointer("/status/podIP").cloned().unwrap_or(Value::Null),
                "containerStatuses": [{"state": {"terminated": {"exitCode": code}}}],
            });
        }
    }

    /// Answers every request whose method is `method` and path contains `fragment` with `status`.
    pub fn fail(&self, method: &str, fragment: &str, status: u16) {
        lock(&self.state)
            .failures
            .push((method.to_owned(), fragment.to_owned(), status));
    }

    /// Every request, in the order they came.
    #[must_use]
    pub fn requests(&self) -> Vec<KubeRecorded> {
        lock(&self.state).requests.clone()
    }

    /// The `METHOD /resource[/name]` of every request, without the namespace's path, in the order they came.
    #[must_use]
    pub fn calls(&self) -> Vec<String> {
        lock(&self.state)
            .requests
            .iter()
            .map(|each| {
                let short = each
                    .path
                    .strip_prefix("/api/v1/namespaces/")
                    .and_then(|rest| rest.split_once('/'))
                    .map_or(each.path.clone(), |(_, rest)| format!("/{rest}"));
                format!("{} {short}", each.method)
            })
            .collect()
    }

    /// The pod `name` as the API keeps it.
    #[must_use]
    pub fn pod(&self, name: &str) -> Option<Value> {
        lock(&self.state).pods.get(name).cloned()
    }

    /// The names of the pods.
    #[must_use]
    pub fn pods(&self) -> Vec<String> {
        lock(&self.state).pods.keys().cloned().collect()
    }

    /// The names of the secrets.
    #[must_use]
    pub fn secrets(&self) -> Vec<String> {
        lock(&self.state).secrets.keys().cloned().collect()
    }

    /// The text of the secret `name`'s only item, decoded.
    #[must_use]
    pub fn secret_text(&self, name: &str) -> Option<String> {
        let held = lock(&self.state);
        let data = held.secrets.get(name)?.pointer("/data/key")?.as_str()?;
        String::from_utf8(data_encoding::BASE64.decode(data.as_bytes()).ok()?).ok()
    }

    /// The names of the claims.
    #[must_use]
    pub fn claims(&self) -> Vec<String> {
        lock(&self.state).claims.keys().cloned().collect()
    }
}

impl Drop for KubeStandin {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(accept) = self.accept.take() {
            let _ = accept.join();
        }
    }
}

fn serve<S: Read + Write>(mut stream: S, certified: bool, state: &Mutex<Inner>) {
    let Some(request) = read_request(&mut stream) else {
        return;
    };
    answer(&mut stream, &request, certified, state);
}

type Answer = (u16, Vec<u8>);

fn reply(status: u16, value: &Value) -> Answer {
    (status, value.to_string().into_bytes())
}

fn failure(status: u16, reason: &str, message: &str) -> Answer {
    reply(
        status,
        &json!({"kind": "Status", "apiVersion": "v1", "status": "Failure", "message": message, "reason": reason, "code": status}),
    )
}

fn answer<S: Write>(stream: &mut S, request: &Request, certified: bool, state: &Mutex<Inner>) {
    let query = request
        .query
        .iter()
        .map(|(key, value)| format!("{key}={value}"))
        .collect::<Vec<_>>()
        .join("&");
    let (status, body) = {
        let mut held = lock(state);
        held.requests.push(KubeRecorded {
            method: request.method.clone(),
            path: request.path.clone(),
            query,
            body: request.body.clone(),
            authorization: request.authorization.clone(),
            client_certificate: certified,
        });
        route(&mut held, request)
    };
    respond(stream, status, "application/json", &body);
}

/// What a request asks, as the `Role`'s rule words it: the resource, the verb, and the name when there is one.
fn parts(path: &str, method: &str) -> Option<(String, &'static str, Option<String>)> {
    let rest = path.strip_prefix("/api/v1/namespaces/")?;
    let mut parts = rest.split('/').skip(1);
    let resource = parts.next()?.to_owned();
    let name = parts.next().map(str::to_owned);
    let verb = match (method, name.is_some()) {
        ("GET", true) => "get",
        ("GET", false) => "list",
        ("POST", false) => "create",
        ("DELETE", true) => "delete",
        _ => return None,
    };
    Some((resource, verb, name))
}

fn matches_selector(selector: Option<&str>, object: &Value) -> bool {
    let Some(selector) = selector else {
        return true;
    };
    selector.split(',').all(|each| {
        each.split_once('=').is_some_and(|(key, value)| {
            object
                .pointer(&format!("/metadata/labels/{}", key.replace('/', "~1")))
                .and_then(Value::as_str)
                == Some(value)
        })
    })
}

fn route(held: &mut Inner, request: &Request) -> Answer {
    if let Some(token) = &held.token
        && request.authorization.as_deref() != Some(&format!("Bearer {token}"))
    {
        return failure(401, "Unauthorized", "Unauthorized");
    }
    let Some((resource, verb, name)) = parts(&request.path, &request.method) else {
        return failure(
            404,
            "NotFound",
            "the server could not find the requested resource",
        );
    };
    if let Some(rules) = &held.role
        && !rules
            .iter()
            .any(|(allowed, verbs)| *allowed == resource && verbs.iter().any(|each| each == verb))
    {
        return failure(
            403,
            "Forbidden",
            &format!("{resource} is forbidden: the role does not allow {verb}"),
        );
    }
    if let Some(status) = held
        .failures
        .iter()
        .find(|(method, fragment, _)| {
            *method == request.method && request.path.contains(fragment.as_str())
        })
        .map(|(_, _, status)| *status)
    {
        return failure(status, "Injected", "refused by the stand-in");
    }
    let label_selector = request
        .query
        .iter()
        .find(|(key, _)| key == "labelSelector")
        .map(|(_, value)| value.clone());
    match (request.method.as_str(), name) {
        ("GET", None) => {
            let items: Vec<Value> = collection(held, &resource)
                .values()
                .filter(|object| matches_selector(label_selector.as_deref(), object))
                .cloned()
                .collect();
            reply(
                200,
                &json!({"kind": "List", "apiVersion": "v1", "items": items}),
            )
        }
        ("GET", Some(name)) => collection(held, &resource).get(&name).map_or_else(
            || failure(404, "NotFound", &format!("{resource} \"{name}\" not found")),
            |found| reply(200, found),
        ),
        ("DELETE", Some(name)) => {
            if collection(held, &resource).remove(&name).is_some() {
                reply(
                    200,
                    &json!({"kind": "Status", "apiVersion": "v1", "status": "Success"}),
                )
            } else {
                failure(404, "NotFound", &format!("{resource} \"{name}\" not found"))
            }
        }
        ("POST", None) => create(held, &resource, request),
        _ => failure(
            404,
            "NotFound",
            "the server could not find the requested resource",
        ),
    }
}

fn collection<'a>(held: &'a mut Inner, resource: &str) -> &'a mut BTreeMap<String, Value> {
    match resource {
        "pods" => &mut held.pods,
        "secrets" => &mut held.secrets,
        _ => &mut held.claims,
    }
}

fn create(held: &mut Inner, resource: &str, request: &Request) -> Answer {
    let Ok(mut object) = serde_json::from_slice::<Value>(&request.body) else {
        return failure(400, "BadRequest", "the body is not JSON");
    };
    let Some(name) = object
        .pointer("/metadata/name")
        .and_then(Value::as_str)
        .map(str::to_owned)
    else {
        return failure(422, "Invalid", "metadata.name: Required value");
    };
    if !matches!(resource, "pods" | "secrets" | "persistentvolumeclaims") {
        return failure(
            404,
            "NotFound",
            "the server could not find the requested resource",
        );
    }
    if collection(held, resource).contains_key(&name) {
        return failure(
            409,
            "AlreadyExists",
            &format!("{resource} \"{name}\" already exists"),
        );
    }
    held.next += 1;
    object["metadata"]["uid"] = json!(format!("{:032x}", held.next));
    if resource == "pods" {
        if held.drop_host_users {
            object["spec"]
                .as_object_mut()
                .map(|spec| spec.remove("hostUsers"));
        }
        let missing_secret = object
            .pointer("/spec/volumes")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|volume| volume.pointer("/secret/secretName").and_then(Value::as_str))
            .any(|secret| !held.secrets.contains_key(secret));
        let missing_claim = object
            .pointer("/spec/volumes")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|volume| {
                volume
                    .pointer("/persistentVolumeClaim/claimName")
                    .and_then(Value::as_str)
            })
            .any(|claim| !held.claims.contains_key(claim));
        object["status"] = if let Some((reason, message)) = &held.waiting {
            json!({"phase": "Pending", "containerStatuses": [{"state": {"waiting": {"reason": reason, "message": message}}}]})
        } else if held.pending || missing_secret || missing_claim {
            json!({"phase": "Pending", "containerStatuses": [{"state": {"waiting": {"reason": "ContainerCreating"}}}]})
        } else {
            json!({
                "phase": "Running",
                "podIP": format!("10.1.0.{}", 1 + held.next % 250),
                "startTime": "2026-11-30T10:20:30Z",
                "containerStatuses": [{"state": {"running": {}}}],
            })
        };
    }
    let stored = object.clone();
    collection(held, resource).insert(name, stored);
    reply(201, &object)
}
