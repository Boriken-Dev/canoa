//! The proxy's client identities as the rows of a Settings section: the `proxy` session service whose control methods list, add,
//! edit, check and remove them and take the file and the password of each, and the `proxy` section that draws them.
//!
//! A row is one entry of `[ext.proxy] identities` that carries a `name`. Its file and its password are secrets of the host's store
//! (`proxy_identity_NAME`, `proxy_identity_NAME_password`) that arrive apart from the row, through the section's `input` method, so
//! they are in no write of settings. What a row shows of its identity is whose certificate it is and until when: never the key, the
//! file or the password, and a refusal names the cause and quotes none of them. An entry written by hand in canoa.cfg is listed
//! too, and changed there.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "a lock around a file's read and write is std's"
)]

use std::sync::{Mutex, PoisonError};

use canoa::reach::HostReach;
use canoa::session_service::{
    Context, ControlCall, ControlReply, Outcome, Refusal, Resume, ServiceHost, ServiceInfo,
    SessionService, ToolCall,
};
use canoa::settings_section::{Collection, InputControl, KindInput, SectionInfo, SettingsSection};
use coqui_acp_api::mcp::ToolResult;
use guatiao::library::ProviderError;
use guatiao::{FromValue, Map, Provider, Schema, Secret, ToValue, Value};
use guatiao_intake::Form;
use guatiao_serde::Serde;

use crate::identity::{Identity, IdentityError};
use crate::{ID, IdentitySettings, ProxySettings};

/// The id of the session service and of the section: the namespace of the control methods (`proxy/list`).
pub const SERVICE: &str = ID;

/// The id of the kind of row a section holds, which `kind` names in each call.
pub const KIND: &str = "identity";

/// The input that takes the identity's file.
pub const FILE_INPUT: &str = "identity";

/// The input that takes the file's or the key's password.
pub const PASSWORD_INPUT: &str = "password";

/// The longest name of a row, so the secrets it names stay ids.
const MAX_NAME: usize = 32;

/// Reads and writes of `[ext.proxy]` go one at a time, so two rows added together do not undo one another.
static WRITES: Mutex<()> = Mutex::new(());

/// The id of the secret that holds the file of the row `name`.
#[must_use]
pub fn identity_secret(name: &str) -> String {
    format!("proxy_identity_{name}")
}

/// The id of the secret that holds the password of the row `name`.
#[must_use]
pub fn password_secret(name: &str) -> String {
    format!("proxy_identity_{name}_password")
}

/// The proxy's identities as rows: the control methods of the namespace `proxy`. It gives a session nothing.
#[derive(Default, Debug, Clone, Copy, Provider)]
#[provider(SessionService, id = "proxy_service", crate = ::coqui_acp_api::guatiao)]
pub struct ProxyService;

/// What a row's form asks for: the hosts the identity is presented to.
#[derive(ToValue, FromValue, Schema, Form, Debug, Clone, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao)]
pub struct IdentityForm {
    /// The hosts that ask for the certificate, one on each line: a name, `*.name` for the name and what is under it, or an address,
    /// on any port. The proxy reads the traffic of these hosts and only these.
    #[schema(title = "Hosts")]
    #[form(placeholder = "api.example.com")]
    pub hosts: Vec<String>,
}

/// `[ext.proxy]` as the section rewrites it: the identities it manages, and every other member as the file has it.
#[derive(ToValue, FromValue, Debug)]
#[map(crate = ::coqui_acp_api::guatiao)]
struct Table {
    /// The members this section does not manage, kept as they are.
    #[map(flatten)]
    rest: Serde<serde_json::Map<String, serde_json::Value>>,
    /// `identities`, left out of the file once there is none.
    #[map(default, skip_serializing_if = Vec::is_empty)]
    identities: Vec<IdentitySettings>,
}

/// What `proxy/list` answers: the rows, and the kinds a row may be of.
#[derive(ToValue, Debug)]
#[map(crate = ::coqui_acp_api::guatiao)]
struct ListReply {
    identities: Vec<RowInfo>,
    kinds: Vec<KindInfo>,
}

/// One row as the section shows it.
#[derive(ToValue, Debug, Clone, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao)]
pub struct RowInfo {
    /// Its name, which every other method takes.
    pub name: String,
    /// Its kind, [`KIND`].
    pub kind: String,
    /// Where it stands: waiting for its file or its password, ready, expired, or why its identity cannot be used.
    pub state: String,
    /// What the row says of itself: its hosts, the secret the file is kept as, the certificate's subject and end date.
    pub details: Vec<String>,
    /// The values its form was made with.
    pub settings: RowSettings,
}

/// The values of a row's form.
#[derive(ToValue, Debug, Clone, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao)]
pub struct RowSettings {
    /// The hosts it is presented to.
    pub hosts: Vec<String>,
}

/// One kind of row, as `proxy/list` describes it.
#[derive(ToValue, Debug)]
#[map(crate = ::coqui_acp_api::guatiao)]
struct KindInfo {
    id: String,
    title: String,
    description: String,
    schema: Value,
    form: Value,
    inputs: Vec<KindInput>,
}

/// What `proxy/test` answers.
#[derive(ToValue, Debug)]
#[map(crate = ::coqui_acp_api::guatiao)]
struct TestReply {
    ok: bool,
    message: Option<String>,
    problem: Option<String>,
}

/// What a call that changes a row answers.
#[derive(ToValue, Debug)]
#[map(crate = ::coqui_acp_api::guatiao)]
struct Done {
    done: bool,
}

/// What `proxy/list` takes: nothing.
#[derive(FromValue, Debug)]
#[map(crate = ::coqui_acp_api::guatiao)]
struct NoParams {}

/// What `proxy/test` and `proxy/remove` take.
#[derive(FromValue, Debug)]
#[map(crate = ::coqui_acp_api::guatiao)]
struct NameParams {
    name: Option<String>,
}

/// What `proxy/add` and `proxy/edit` take: the row's name, its kind and the values of its form.
#[derive(FromValue, Debug)]
#[map(crate = ::coqui_acp_api::guatiao)]
struct RowParams {
    /// What the host says of the caller: it may read secrets, so it may name one.
    may_keep_at_destination: Option<bool>,
    name: Option<String>,
    kind: Option<String>,
    hosts: Option<Vec<String>>,
}

/// What `proxy/input` takes. `request` is the key and the link the host verified; the section does not use it.
#[derive(FromValue)]
#[map(crate = ::coqui_acp_api::guatiao)]
struct InputParams {
    name: Option<String>,
    kind: Option<String>,
    input: Option<String>,
    value: Option<Secret<String>>,
}

impl SessionService for ProxyService {
    fn describe(&self) -> Result<ServiceInfo, ProviderError> {
        Ok(ServiceInfo::new(SERVICE, "Local proxy"))
    }

    fn offered(
        &self,
        _context: Context,
        _reach: &dyn HostReach,
        _assistant: bool,
    ) -> Result<bool, ProviderError> {
        Ok(false)
    }

    fn call(
        &self,
        _context: Context,
        _call: ToolCall,
        _reach: &dyn HostReach,
    ) -> Result<Outcome, ProviderError> {
        Ok(Outcome::answered(&ToolResult::refused(
            "the local proxy gives a session no tools",
        )))
    }

    fn resume(
        &self,
        _context: Context,
        _resume: Resume,
        _reach: &dyn HostReach,
    ) -> Result<Outcome, ProviderError> {
        Ok(Outcome::answered(&ToolResult::refused(
            "the local proxy gives a session no tools",
        )))
    }

    fn control(
        &self,
        context: Context,
        call: ControlCall,
        _reach: &dyn HostReach,
    ) -> Result<ControlReply, ProviderError> {
        let Some(host) = canoa::session_service::host(&context) else {
            return Ok(refused("this host is gone"));
        };
        Ok(match run(&*host, &call) {
            Ok(reply) | Err(reply) => reply,
        })
    }
}

fn bad(why: impl Into<String>) -> ControlReply {
    ControlReply::refused(Refusal::BadParams, why)
}

fn refused(why: impl Into<String>) -> ControlReply {
    ControlReply::refused(Refusal::Refused, why)
}

/// The person's `[ext.proxy]`, read as it is.
fn settings_of(host: &dyn ServiceHost) -> Result<ProxySettings, ControlReply> {
    let text = host.ext_config(ID).map_err(refused)?;
    canoa::typed::from_object::<ProxySettings>(&text)
        .map_err(|why| refused(format!("[ext.proxy]: {why}")))
}

/// Writes `identities` as the member of `[ext.proxy]` that holds them, leaving every other member as it is.
fn write_identities(
    host: &dyn ServiceHost,
    identities: &[IdentitySettings],
) -> Result<(), ControlReply> {
    let text = host.ext_config(ID).map_err(refused)?;
    let mut table = canoa::typed::from_object::<Table>(&text)
        .map_err(|why| refused(format!("[ext.proxy]: {why}")))?;
    // A flattened map is read from the whole table, so it holds the old rows too: the new ones replace them.
    table.rest.0.remove("identities");
    table.identities = identities.to_vec();
    let written = if table.rest.is_empty() && table.identities.is_empty() {
        None
    } else {
        Some(canoa::typed::to_json(&table).map_err(refused)?)
    };
    host.set_ext_config(ID, written.as_deref()).map_err(refused)
}

/// Why `host` cannot be a host of an identity, or `None`.
fn host_problem(host: &str) -> Option<&'static str> {
    (host.is_empty() || host.contains(|c: char| c.is_whitespace() || c == ','))
        .then_some("a host is a name, `*.name` or an address, with no space or comma")
}

/// The name of a row, checked: a word that the secrets it names can be made from.
fn named(value: Option<String>) -> Result<String, ControlReply> {
    let name = value.map(|text| text.trim().to_owned()).unwrap_or_default();
    if canoa::setup::word(&name, MAX_NAME) {
        Ok(name)
    } else {
        Err(bad(format!(
            "a name is 1 to {MAX_NAME} of a-z, 0-9, _, . and -"
        )))
    }
}

/// The kind a call names, which is the one this section has.
fn kind_of(kind: Option<&str>) -> Result<(), ControlReply> {
    match kind {
        None | Some(KIND) => Ok(()),
        Some(_) => Err(bad(format!("the only kind of row is {KIND}"))),
    }
}

/// The hosts of an add or an edit: at least one, each usable.
fn hosts_of(hosts: Option<Vec<String>>) -> Result<Vec<String>, ControlReply> {
    let hosts: Vec<String> = hosts
        .unwrap_or_default()
        .into_iter()
        .map(|host| host.trim().to_owned())
        .filter(|host| !host.is_empty())
        .collect();
    if hosts.is_empty() {
        return Err(bad("name at least one host"));
    }
    if let Some(why) = hosts.iter().find_map(|host| host_problem(host)) {
        return Err(bad(why));
    }
    Ok(hosts)
}

/// A row of `[ext.proxy]` that this section manages, found by its name.
fn managed<'a>(
    settings: &'a ProxySettings,
    name: &str,
) -> Result<(usize, &'a IdentitySettings), ControlReply> {
    settings
        .identities
        .iter()
        .enumerate()
        .find(|(_, identity)| identity.name.as_deref() == Some(name))
        .ok_or_else(|| {
            refused(format!(
                "there is no identity {name} here: one written in {} is changed there",
                canoa::brand::CONFIG_FILE
            ))
        })
}

fn run(host: &dyn ServiceHost, call: &ControlCall) -> Result<ControlReply, ControlReply> {
    match call.method.as_str() {
        "list" => {
            call.params::<NoParams>()?;
            let settings = settings_of(host)?;
            Ok(ControlReply::ok_with(&ListReply {
                identities: rows(host, &settings),
                kinds: vec![kind().map_err(refused)?],
            }))
        }
        "add" => {
            let given: RowParams = call.params()?;
            kind_of(given.kind.as_deref())?;
            let name = named(given.name)?;
            let hosts = hosts_of(given.hosts)?;
            let _only = WRITES.lock().unwrap_or_else(PoisonError::into_inner);
            let mut settings = settings_of(host)?;
            // The names a new identity is kept under may already hold secrets of one that was taken out of the file by hand.
            if given.may_keep_at_destination != Some(true) {
                for id in [identity_secret(&name), password_secret(&name)] {
                    if host.ext_secret(&id).map_err(refused)?.is_some() {
                        return Err(named_refusal("name"));
                    }
                }
            }
            if settings
                .identities
                .iter()
                .any(|identity| identity.name.as_deref() == Some(&name))
            {
                return Err(refused(format!("there is already an identity {name}")));
            }
            settings.identities.push(IdentitySettings {
                name: Some(name.clone()),
                hosts,
                identity_secret: identity_secret(&name),
                password_secret: None,
            });
            write_identities(host, &settings.identities)?;
            Ok(ControlReply::ok_with(&Done { done: true }))
        }
        "edit" => {
            let given: RowParams = call.params()?;
            kind_of(given.kind.as_deref())?;
            let name = named(given.name)?;
            let hosts = hosts_of(given.hosts)?;
            let _only = WRITES.lock().unwrap_or_else(PoisonError::into_inner);
            let mut settings = settings_of(host)?;
            let (at, _) = managed(&settings, &name)?;
            if given.may_keep_at_destination != Some(true) && settings.identities[at].hosts != hosts
            {
                return Err(named_refusal("hosts"));
            }
            settings.identities[at].hosts = hosts;
            write_identities(host, &settings.identities)?;
            Ok(ControlReply::ok_with(&Done { done: true }))
        }
        "remove" => {
            let name = named(call.params::<NameParams>()?.name)?;
            let _only = WRITES.lock().unwrap_or_else(PoisonError::into_inner);
            let mut settings = settings_of(host)?;
            let (at, _) = managed(&settings, &name)?;
            let gone = settings.identities.remove(at);
            write_identities(host, &settings.identities)?;
            // The secrets go once nothing names them: a failure to forget one leaves a secret nobody uses, and is said.
            for id in std::iter::once(&gone.identity_secret).chain(&gone.password_secret) {
                host.forget_ext_secret(id).map_err(|why| {
                    refused(format!(
                        "the identity is removed, but its secret {id} was not forgotten: {why}"
                    ))
                })?;
            }
            Ok(ControlReply::ok_with(&Done { done: true }))
        }
        "test" => {
            let name = named(call.params::<NameParams>()?.name)?;
            let settings = settings_of(host)?;
            let identity = settings
                .identities
                .iter()
                .find(|identity| identity.name.as_deref() == Some(&name))
                .ok_or_else(|| refused(format!("there is no identity {name}")))?;
            Ok(ControlReply::ok_with(&match inspect(host, identity) {
                Inspected {
                    ready: true,
                    details,
                    ..
                } => TestReply {
                    ok: true,
                    message: Some(details.join(", ")),
                    problem: None,
                },
                Inspected { state, .. } => TestReply {
                    ok: false,
                    message: None,
                    problem: Some(state),
                },
            }))
        }
        "input" => {
            let given: InputParams = call.params()?;
            kind_of(given.kind.as_deref())?;
            let name = named(given.name)?;
            let Some(value) = given.value else {
                return Err(bad("value is needed"));
            };
            let _only = WRITES.lock().unwrap_or_else(PoisonError::into_inner);
            take_input(host, &name, given.input.as_deref(), value.expose())?;
            Ok(ControlReply::ok_with(&Done { done: true }))
        }
        _ => Err(ControlReply::refused(
            Refusal::NotFound,
            "this service has no such method",
        )),
    }
}

/// The refusal of a change to where an identity is presented, for a caller that may not read secrets.
fn named_refusal(setting: &str) -> ControlReply {
    refused(
        canoa::destination::Refused {
            secret: "identity_secret".to_owned(),
            setting: setting.to_owned(),
            why: canoa::destination::Why::Named,
        }
        .wire(),
    )
}

/// Keeps one input of the row `name`: its file, or its password. Nothing of it is in an answer.
fn take_input(
    host: &dyn ServiceHost,
    name: &str,
    input: Option<&str>,
    value: &str,
) -> Result<(), ControlReply> {
    let settings = settings_of(host)?;
    let (at, row) = managed(&settings, name)?;
    match input {
        Some(FILE_INPUT) => {
            let text = file_text(value)?;
            // A file that needs its password is kept: the password may come next. Any other reason it cannot be used is said now.
            match Identity::load(&text, "") {
                Ok(_) | Err(IdentityError::WrongPassword) => {}
                Err(why) => return Err(refused(why.to_string())),
            }
            host.put_ext_secret(&row.identity_secret, &text)
                .map_err(refused)
        }
        Some(PASSWORD_INPUT) => {
            if value.is_empty() {
                return Err(bad("the password is empty"));
            }
            if let Some(file) = host.ext_secret(&row.identity_secret).map_err(refused)?
                && matches!(
                    Identity::load(&file, value),
                    Err(IdentityError::WrongPassword)
                )
            {
                return Err(refused(IdentityError::WrongPassword.to_string()));
            }
            let id = row
                .password_secret
                .clone()
                .unwrap_or_else(|| password_secret(name));
            host.put_ext_secret(&id, value).map_err(refused)?;
            if row.password_secret.is_none() {
                let mut identities = settings.identities.clone();
                identities[at].password_secret = Some(id);
                write_identities(host, &identities)?;
            }
            Ok(())
        }
        _ => Err(bad(format!(
            "an identity takes the inputs {FILE_INPUT} and {PASSWORD_INPUT}"
        ))),
    }
}

/// The text a secret keeps of a file given as base64: the file's own text when it is text (PEM), else base64 of its bytes
/// (PKCS#12), which is what [`Identity::load`] reads.
fn file_text(encoded: &str) -> Result<String, ControlReply> {
    let compact: String = encoded.chars().filter(|c| !c.is_whitespace()).collect();
    let bytes = data_encoding::BASE64_NOPAD
        .decode(compact.trim_end_matches('=').as_bytes())
        .map_err(|_| bad("the file is not base64 text"))?;
    if bytes.is_empty() {
        return Err(bad("the file is empty"));
    }
    Ok(match std::str::from_utf8(&bytes) {
        Ok(text) if !text.contains('\0') => text.to_owned(),
        _ => data_encoding::BASE64.encode(&bytes),
    })
}

/// What a row says of its identity.
struct Inspected {
    /// Whether the identity opens and is usable now.
    ready: bool,
    /// Where it stands.
    state: String,
    /// The hosts, the secret and, once it opens, the certificate's subject and end date.
    details: Vec<String>,
}

/// Opens the identity a row names with what the store holds, and says where it stands.
fn inspect(host: &dyn ServiceHost, identity: &IdentitySettings) -> Inspected {
    let mut details = vec![
        format!("Hosts {}", identity.hosts.join(", ")),
        format!("File kept as {}", identity.identity_secret),
    ];
    let waiting = |state: &str, details| Inspected {
        ready: false,
        state: state.to_owned(),
        details,
    };
    let file = match host.ext_secret(&identity.identity_secret) {
        Ok(Some(file)) => file,
        Ok(None) => return waiting("waiting for its file", details),
        Err(why) => return waiting(&format!("its file cannot be read: {why}"), details),
    };
    let password = match &identity.password_secret {
        None => String::new(),
        Some(id) => match host.ext_secret(id) {
            Ok(Some(password)) => password,
            Ok(None) => return waiting("waiting for its password", details),
            Err(why) => return waiting(&format!("its password cannot be read: {why}"), details),
        },
    };
    match Identity::load(&file, &password).and_then(|opened| opened.summary()) {
        Ok(summary) => {
            details.push(format!("Subject {}", summary.subject));
            details.push(format!("Ends {}", summary.not_after));
            let state = if summary.expired {
                format!("expired: its certificate ends {}", summary.not_after)
            } else {
                "ready".to_owned()
            };
            Inspected {
                ready: !summary.expired,
                state,
                details,
            }
        }
        Err(IdentityError::WrongPassword) if identity.password_secret.is_none() => {
            waiting("waiting for its password", details)
        }
        Err(why) => waiting(&why.to_string(), details),
    }
}

/// The rows of `[ext.proxy] identities`, as the section lists them.
fn rows(host: &dyn ServiceHost, settings: &ProxySettings) -> Vec<RowInfo> {
    settings
        .identities
        .iter()
        .enumerate()
        .map(|(at, identity)| {
            let mut seen = inspect(host, identity);
            if !settings.enabled {
                seen.details
                    .push("The proxy is off: set `enabled = true` under `[ext.proxy]`".to_owned());
            }
            let name = identity
                .name
                .clone()
                .unwrap_or_else(|| format!("canoa_cfg_{}", at + 1));
            if identity.name.is_none() {
                seen.details.push(format!(
                    "Written in {}: changed there",
                    canoa::brand::CONFIG_FILE
                ));
            }
            RowInfo {
                name,
                kind: KIND.to_owned(),
                state: seen.state,
                details: seen.details,
                settings: RowSettings {
                    hosts: identity.hosts.clone(),
                },
            }
        })
        .collect()
}

/// The one kind of row: its form, and the two inputs beside it.
fn kind() -> Result<KindInfo, String> {
    let (schema, form) =
        canoa::settings::describe::<IdentityForm>().map_err(|why| why.to_string())?;
    let mut file = KindInput::new(FILE_INPUT, "Identity file", InputControl::File);
    file.detail = Some(
        "A PKCS#12 file (.p12, .pfx) or a PEM file with the certificate chain and the private key. Its subject and end date are shown; the key never is."
            .to_owned(),
    );
    file.required = true;
    let mut password = KindInput::new(PASSWORD_INPUT, "Password", InputControl::Secret);
    password.detail =
        Some("Only when the file or its key has one; a file with none needs none.".to_owned());
    Ok(KindInfo {
        id: KIND.to_owned(),
        title: "Client identity".to_owned(),
        description: "What the proxy presents to the services that ask for a client certificate."
            .to_owned(),
        schema,
        form,
        inputs: vec![file, password],
    })
}

/// The page of Settings the identities are on, the section `proxy`; its provider id differs from the service's, since a registry
/// holds one provider for each id. Its rows are the service's own methods, so it asks for no form.
#[derive(Default, Debug, Clone, Copy, Provider)]
#[provider(SettingsSection, id = "proxy_section", crate = ::coqui_acp_api::guatiao)]
pub struct ProxySection;

impl SettingsSection for ProxySection {
    fn describe(&self) -> Result<SectionInfo, ProviderError> {
        let mut info = SectionInfo::new(SERVICE, "Local proxy");
        info.group = Some("App".to_owned());
        info.icon = Some("security".to_owned());
        info.help = Some(
            "Client certificates the local proxy presents for the hosts you name, which ask for one. Turn the proxy on with `enabled = true` under `[ext.proxy]`."
                .to_owned(),
        );
        info.keywords =
            Some("proxy client certificate identity pkcs12 p12 pfx pem mtls mutual tls".to_owned());
        let mut identities = Collection::new(
            "proxy/list",
            "proxy/add",
            "proxy/remove",
            "identities",
            "kinds",
            "kind",
        );
        identities.test = Some("proxy/test".to_owned());
        identities.edit = Some("proxy/edit".to_owned());
        identities.input = Some("proxy/input".to_owned());
        identities.add_label = Some("Add identity".to_owned());
        identities.empty = Some("No client identity".to_owned());
        identities.empty_help = Some(
            "Hosts that ask for a client certificate are reached blind until an identity names them.".to_owned(),
        );
        identities.kind_label = Some("Kind".to_owned());
        identities.test_label = Some("Check identity".to_owned());
        identities.remove_note = Some(
            "Takes the identity and its password out of the secret store; the proxy then carries those hosts blind again.".to_owned(),
        );
        info.collection = Some(identities);
        Ok(info)
    }

    // typed-boundary: free-form the kind's slot is a guatiao value, and this section keeps no values of its own
    fn read(&self, _reach: &dyn HostReach) -> Result<Value, ProviderError> {
        Ok(Value::from(Map::new()))
    }

    // typed-boundary: free-form the kind's slot is a guatiao value, and this section keeps no values of its own
    fn write(&self, _values: Value, _reach: &dyn HostReach) -> Result<(), ProviderError> {
        Ok(())
    }
}
