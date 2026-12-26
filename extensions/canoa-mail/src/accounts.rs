//! The mail accounts of `canoa.cfg` and the passwords that rest in the host's secrets: listing them, adding one, removing one.
//! A password arrives with the account and goes to the host's store; `canoa.cfg` keeps the id it rests under and never the password.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "environment variables are std's"
)]

use crate::mail_backend::{BackendInfo, ValidateRequest};
use canoa::session_service::ServiceHost;
use canoa::settings_section::SECRET_PLACEHOLDER;
use coqui_acp_api::guatiao::ToValue;
use guatiao_serde::Serde;
use serde_json::{Map, Value, json};
use zeroize::Zeroize as _;

use crate::config::{MailAccount, MailConfig, SERVICE};
use crate::forms;
use crate::mailboxes::{BackendCatalog, PASSWORD_KEY, redacted_settings};

/// Why an account could not be added, listed or removed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Failed {
    /// Whether the request itself was wrong (a name taken, a setting missing), rather than the host failing to carry it out.
    pub(crate) usage: bool,
    pub(crate) why: String,
    /// The text `why` was made from and its values, for the ones that have a translation (`texts`).
    said: Option<(&'static str, Vec<(&'static str, String)>)>,
}

impl Failed {
    pub(crate) fn usage(why: impl Into<String>) -> Self {
        Self {
            usage: true,
            why: why.into(),
            said: None,
        }
    }

    pub(crate) fn run(why: impl Into<String>) -> Self {
        Self {
            usage: false,
            why: why.into(),
            said: None,
        }
    }

    /// A request that was wrong, said by `template` (its `{name}`s filled by `values`), which `texts` can say in another language.
    pub(crate) fn usage_of(template: &'static str, values: &[(&'static str, &str)]) -> Self {
        let owned: Vec<(&'static str, String)> = values
            .iter()
            .map(|(name, value)| (*name, (*value).to_owned()))
            .collect();
        Self {
            usage: true,
            why: crate::texts::said("", template, values),
            said: Some((template, owned)),
        }
    }

    /// What to tell the person, in `language`.
    pub(crate) fn in_language(&self, language: &str) -> String {
        match &self.said {
            Some((template, values)) => {
                let values: Vec<(&str, &str)> = values
                    .iter()
                    .map(|(name, value)| (*name, value.as_str()))
                    .collect();
                crate::texts::said(language, template, &values)
            }
            None => self.why.clone(),
        }
    }
}

/// What `mail/add` is told about the account; sensitive fields are extracted before writing `canoa.cfg`.
#[derive(Clone, Debug, Default)]
pub(crate) struct NewAccount {
    pub(crate) backend: String,
    pub(crate) id: Option<String>,
    pub(crate) password_env: Option<String>,
    pub(crate) timeout_secs: Option<u64>,
    pub(crate) settings: Map<String, Value>,
}

struct ExtractedSecret {
    settings: Map<String, Value>,
    secret_key: String,
    secret: Option<String>,
}

fn extract_secret(info: &BackendInfo, raw: &Map<String, Value>) -> Result<ExtractedSecret, String> {
    let secret_key = BackendCatalog::secret_field(info);
    let mut cleaned = Map::new();
    let mut secret: Option<String> = None;
    for (k, v) in raw {
        if k == PASSWORD_KEY || k == &secret_key {
            if v.as_str() == Some(SECRET_PLACEHOLDER) {
                return Err(format!("{k} was left as it was but none is kept"));
            }
            if let Some(text) = v.as_str().map(str::trim).filter(|s| !s.is_empty()) {
                secret = Some(text.to_owned());
            } else if !v.is_null() && v.as_str().is_none() {
                return Err(format!("{k} must be text"));
            }
        } else {
            cleaned.insert(k.clone(), v.clone());
        }
    }
    Ok(ExtractedSecret {
        settings: cleaned,
        secret_key,
        secret,
    })
}

/// A setting as canoa.cfg can hold it: text, a number, a flag or a list of those. `null` is not written.
fn setting_value(value: &Value) -> Result<Option<Value>, String> {
    match value {
        Value::Null => Ok(None),
        Value::Bool(_) | Value::String(_) => Ok(Some(value.clone())),
        Value::Number(n) => {
            if n.is_i64() || n.is_u64() || n.is_f64() {
                Ok(Some(value.clone()))
            } else {
                Err("number out of range".to_owned())
            }
        }
        Value::Array(items) => {
            for item in items {
                match item {
                    Value::String(_) | Value::Bool(_) => {}
                    Value::Number(n) if n.is_i64() => {}
                    Value::Number(_) => {
                        return Err("unsupported number in array setting".to_owned());
                    }
                    _ => return Err("unsupported nested item in array setting".to_owned()),
                }
            }
            Ok(Some(value.clone()))
        }
        Value::Object(_) => Err("nested objects are not supported in mail settings".to_owned()),
    }
}

/// `[host.services.mail.accounts.NAME]`: the table of canoa.cfg that holds an account. The backend's own settings stand beside the
/// members this service reads.
#[derive(ToValue, Debug)]
#[map(crate = ::coqui_acp_api::guatiao)]
pub(crate) struct AccountTable {
    backend: String,
    id: Option<String>,
    password_env: Option<String>,
    timeout_secs: Option<u64>,
    #[map(flatten)]
    settings: Serde<Map<String, Value>>,
}

/// `account` as the table of canoa.cfg that holds it.
fn block_of(
    backend: &str,
    id: Option<&str>,
    password_env: Option<&str>,
    timeout_secs: Option<u64>,
    settings: &Map<String, Value>,
) -> Result<AccountTable, Failed> {
    let mut kept = Map::new();
    for (k, v) in settings {
        if let Some(val) = setting_value(v).map_err(Failed::usage)? {
            kept.insert(k.clone(), val);
        }
    }
    Ok(AccountTable {
        backend: backend.to_owned(),
        id: id.map(str::to_owned),
        password_env: password_env.map(str::to_owned),
        timeout_secs,
        settings: Serde::from(kept),
    })
}

fn block_of_account(account: &MailAccount) -> Result<AccountTable, Failed> {
    block_of(
        &account.backend,
        account.id.as_deref(),
        account.password_env.as_deref(),
        Some(account.timeout_secs),
        &account.settings,
    )
}

fn set_account(
    host: &dyn ServiceHost,
    name: &str,
    block: Option<&AccountTable>,
) -> Result<(), Failed> {
    let text = block
        .map(canoa::typed::to_json)
        .transpose()
        .map_err(Failed::run)?;
    host.set_config(SERVICE, &["accounts", name], text.as_deref())
        .map_err(Failed::run)
}

/// Adds the account `name`: validates through the backend provider, saves the password in the host's secrets, and writes
/// `[host.services.mail.accounts.NAME]`. The id the password rests under, when it does.
pub(crate) fn add(
    host: &dyn ServiceHost,
    config: &MailConfig,
    catalog: &BackendCatalog,
    name: &str,
    new: &NewAccount,
) -> Result<Option<String>, Failed> {
    if config.accounts.contains_key(name) {
        return Err(Failed::usage_of(
            "a mail account called {name} exists",
            &[("name", name)],
        ));
    }
    if new.id.is_some() {
        return Err(Failed::usage(
            canoa::destination::refusal(PASSWORD_KEY, "id").wire(),
        ));
    }
    write(host, catalog, name, new, None)
}

/// Changes the account `name` in place, as [`add`] makes one: its name, its backend and the id its password rests under stay;
/// the settings given replace the ones it had, and a password given replaces the saved one while none leaves it as it was.
// typed-boundary: free-form the sensitive member of a mail backend is named by its schema
pub(crate) fn edit(
    rule: canoa::destination::Keep,
    host: &dyn ServiceHost,
    config: &MailConfig,
    catalog: &BackendCatalog,
    name: &str,
    new: &NewAccount,
) -> Result<Option<String>, Failed> {
    let old = config
        .accounts
        .get(name)
        .ok_or_else(|| Failed::usage_of("no mail account is called {name}", &[("name", name)]))?;
    if old.backend != new.backend {
        return Err(Failed::usage_of(
            "the backend of {name} cannot change; add another account",
            &[("name", name)],
        ));
    }
    let entry = catalog
        .get(&new.backend)
        .ok_or_else(|| Failed::usage("the backend is unavailable"))?;
    let schema = forms::expanded(entry.info.schema.as_ref()).map_err(Failed::usage)?;
    let key = BackendCatalog::secret_field(&entry.info);

    if new
        .id
        .as_ref()
        .is_some_and(|id| Some(id) != old.id.as_ref())
    {
        return Err(Failed::usage(
            canoa::destination::refusal(&key, "id").wire(),
        ));
    }
    if (old.id.is_some() || old.password_env.is_some())
        && new.password_env.is_none()
        && ![key.as_str(), PASSWORD_KEY].iter().any(|name| {
            new.settings
                .get(*name)
                .and_then(Value::as_str)
                .is_some_and(|text| !text.trim().is_empty() && text != SECRET_PLACEHOLDER)
        })
    {
        let mut submitted = new.settings.clone();
        let mut comparison = schema.clone();
        if !comparison.is_object() {
            comparison = Value::Object(Map::new());
        }
        comparison["properties"][key.as_str()] = Value::Object(Map::from_iter([(
            "writeOnly".to_owned(),
            Value::Bool(true),
        )]));
        submitted.insert(key.clone(), Value::from(SECRET_PLACEHOLDER));
        canoa::destination::check_kept(rule, &comparison, &old.settings, &submitted)
            .map_err(|why| Failed::usage(why.wire()))?;
        if rule == canoa::destination::Keep::Settings
            && new
                .timeout_secs
                .is_some_and(|secs| secs != old.timeout_secs)
        {
            return Err(Failed::usage(
                canoa::destination::refusal(&key, "timeout_secs").wire(),
            ));
        }
    }
    canoa::destination::check_kept(rule, &schema, &old.settings, &new.settings)
        .map_err(|why| Failed::usage(why.wire()))?;
    let settings = match entry.info.schema.as_ref() {
        Some(schema) => {
            forms::unredact(schema, &new.settings, &old.settings).map_err(Failed::usage)?
        }
        None => new.settings.clone(),
    };
    let kept = NewAccount {
        backend: new.backend.clone(),
        id: new.id.clone().or_else(|| old.id.clone()),
        password_env: new
            .password_env
            .clone()
            .or_else(|| old.password_env.clone()),
        // A time the account never named stays unnamed: an edit that changes nothing writes nothing.
        timeout_secs: new.timeout_secs.or_else(|| {
            (old.timeout_secs != crate::config::DEFAULT_TIMEOUT_SECS).then_some(old.timeout_secs)
        }),
        settings,
    };
    write(host, catalog, name, &kept, Some(old))
}

fn save_password(
    host: &dyn ServiceHost,
    id: &str,
    key: &str,
    secret: &str,
    destination: &canoa::destination::Destination,
) -> Result<(), String> {
    let note = serde_json::to_string(destination).map_err(|why| why.to_string())?;
    host.put_secret(id, "destination", "pending")?;
    host.put_secret(id, key, secret)?;
    host.put_secret(id, "destination", &note)
}

/// Validates `new` and writes `[host.services.mail.accounts.NAME]`, for an account that is new or, with `replacing`, one that is
/// changed where it is.
fn write(
    host: &dyn ServiceHost,
    catalog: &BackendCatalog,
    name: &str,
    new: &NewAccount,
    replacing: Option<&MailAccount>,
) -> Result<Option<String>, Failed> {
    if !crate::config::valid_name(name) {
        return Err(Failed::usage_of(
            "the name is 1 to 32 lower-case letters, digits, - and _",
            &[],
        ));
    }
    let backend = catalog.get(&new.backend).ok_or_else(|| {
        Failed::usage(format!("no mail backend is offered for {:?}", new.backend))
    })?;
    let ExtractedSecret {
        settings: clean_settings,
        secret_key,
        secret: mut inline_secret,
    } = extract_secret(&backend.info, &new.settings).map_err(Failed::usage)?;
    let has_env = new
        .password_env
        .as_deref()
        .is_some_and(|v| !v.trim().is_empty());
    let actual_has_secret = inline_secret.is_some() || new.id.is_some() || has_env;

    // Validate with actual secret availability first; if it fails when no secret is present yet, probe whether supplying a secret satisfies it.
    let settings_json = Value::Object(clean_settings.clone()).to_string();
    let prepared = match backend.validate(
        ValidateRequest::new(settings_json.clone(), actual_has_secret),
        host,
    ) {
        Ok(prepared) => prepared,
        Err(first_err) if !actual_has_secret => {
            match backend.validate(ValidateRequest::new(settings_json.clone(), true), host) {
                Ok(prepared) if prepared.needs_secret => prepared,
                _ => return Err(Failed::run(first_err.to_string())),
            }
        }
        Err(err) => return Err(Failed::run(err.to_string())),
    };

    if !prepared.needs_secret && actual_has_secret {
        let hint = prepared
            .state
            .as_deref()
            .unwrap_or("takes no password, id or password_env");
        return Err(Failed::usage(format!("{} {hint}", new.backend)));
    }

    let provisional_id = if let Some(existing) = &new.id {
        Some(existing.clone())
    } else if prepared.needs_secret && !has_env {
        Some(host.new_id().map_err(Failed::run)?)
    } else {
        None
    };

    let block = block_of(
        &new.backend,
        provisional_id.as_deref(),
        new.password_env.as_deref(),
        new.timeout_secs,
        &clean_settings,
    )?;

    let destination = canoa::destination::destination(
        &new.backend,
        &forms::expanded(backend.info.schema.as_ref()).map_err(Failed::usage)?,
        &clean_settings,
    );
    let mut stored = None;
    let id = if prepared.needs_secret && !has_env && new.id.is_none() {
        let Some(mut secret) = inline_secret.take() else {
            return Err(Failed::usage_of("a user name needs a password", &[]));
        };
        backend
            .validate(ValidateRequest::new(settings_json, true), host)
            .map_err(|error| Failed::run(error.to_string()))?;
        let id = provisional_id.expect("id generated above");
        let saved = save_password(host, &id, &secret_key, &secret, &destination);
        secret.zeroize();
        saved.map_err(Failed::run)?;
        stored = Some(id.clone());
        Some(id)
    } else {
        backend
            .validate(
                ValidateRequest::new(
                    settings_json,
                    inline_secret.is_some() || new.id.is_some() || has_env,
                ),
                host,
            )
            .map_err(|error| Failed::run(error.to_string()))?;
        // A password given for an account that has one replaces it where it rests.
        if replacing.is_some()
            && !has_env
            && let (Some(id), Some(mut secret)) = (provisional_id.as_deref(), inline_secret.take())
        {
            let saved = save_password(host, id, &secret_key, &secret, &destination);
            secret.zeroize();
            saved.map_err(Failed::run)?;
        }
        provisional_id
    };

    if let Err(failed) = set_account(host, name, Some(&block)) {
        if let Some(id) = &stored {
            let _ = host.forget_secrets(id);
        }
        return Err(failed);
    }

    Ok(id)
}

/// Removes the account `name` from `canoa.cfg` and forgets any stored credentials for it.
pub(crate) fn remove(
    host: &dyn ServiceHost,
    config: &MailConfig,
    name: &str,
) -> Result<(), Failed> {
    let account = config
        .accounts
        .get(name)
        .ok_or_else(|| Failed::usage_of("no mail account is called {name}", &[("name", name)]))?;
    let before = block_of_account(account)?;
    set_account(host, name, None)?;
    if let Some(id) = &account.id
        && let Err(why) = host.forget_secrets(id)
    {
        let _ = set_account(host, name, Some(&before));
        return Err(Failed::run(why));
    }
    Ok(())
}

/// Sets `send` of the account `name`, which a backend that can send only on the person's say (Graph, whose sign-in then asks for the
/// permission to send) reads. A backend whose settings have no `send` is refused.
pub(crate) fn allow_send(
    host: &dyn ServiceHost,
    config: &MailConfig,
    catalog: &BackendCatalog,
    name: &str,
    allow: bool,
) -> Result<(), Failed> {
    let account = config
        .accounts
        .get(name)
        .ok_or_else(|| Failed::usage_of("no mail account is called {name}", &[("name", name)]))?;
    let takes = catalog
        .get(&account.backend)
        .and_then(|entry| entry.info.schema.as_ref())
        .is_some_and(|schema| forms::takes(schema, "send"));
    if !takes {
        return Err(Failed::usage_of(
            "the backend {backend} needs no permission to send: it sends as it signs in",
            &[("backend", &account.backend)],
        ));
    }
    let mut settings = account.settings.clone();
    settings.insert("send".to_owned(), json!(allow));
    let block = block_of(
        &account.backend,
        account.id.as_deref(),
        account.password_env.as_deref(),
        Some(account.timeout_secs),
        &settings,
    )?;
    set_account(host, name, Some(&block))
}

/// What an account's credential status is, in plain words. Never exposes the secret.
pub(crate) fn state_of(
    account: &MailAccount,
    catalog: &BackendCatalog,
    host: &dyn ServiceHost,
) -> String {
    if let Some(variable) = account.password_env.as_deref().filter(|v| !v.is_empty()) {
        let set = std::env::var(variable).is_ok_and(|value| !value.is_empty());
        return if set {
            format!("password from {variable}")
        } else {
            format!("needs {variable} set")
        };
    }
    let entry = catalog.get(&account.backend);
    let secret_key = entry
        .map(|e| BackendCatalog::secret_field(&e.info))
        .unwrap_or_else(|| PASSWORD_KEY.to_owned());
    let has_secret = account.id.is_some() || account.password_env.is_some();
    if let Some(entry) = entry {
        let settings_json = Value::Object(account.settings.clone()).to_string();
        if let Ok(prepared) = entry.validate(ValidateRequest::new(settings_json, has_secret), host)
        {
            if let Some(state) = prepared.state {
                return state;
            }
            if !prepared.needs_secret {
                return entry
                    .info
                    .no_secret_state
                    .clone()
                    .unwrap_or_else(|| "ready".to_owned());
            }
        }
    }
    let Some(id) = account.id.as_deref() else {
        return entry
            .and_then(|e| e.info.no_secret_state.clone())
            .unwrap_or_else(|| "needs a password".to_owned());
    };
    let kept = |key: &str| host.secret(id, key);
    match kept(&secret_key) {
        Ok(Some(_)) => "password stored".to_owned(),
        Ok(None) if secret_key != PASSWORD_KEY => match kept(PASSWORD_KEY) {
            Ok(Some(_)) => "password stored".to_owned(),
            Ok(None) => "needs a password".to_owned(),
            Err(_) => "the account store could not be read".to_owned(),
        },
        Ok(None) => "needs a password".to_owned(),
        Err(_) => "the account store could not be read".to_owned(),
    }
}

/// One account as `mail/accounts` shows it.
#[derive(Clone, Debug, ToValue)]
#[map(crate = ::coqui_acp_api::guatiao)]
pub(crate) struct Row {
    pub(crate) name: String,
    pub(crate) backend: String,
    pub(crate) backend_title: String,
    pub(crate) state: String,
    #[map(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) details: Vec<String>,
    #[map(default, skip_serializing_if = "no_settings")]
    pub(crate) settings: Serde<Map<String, Value>>,
    pub(crate) server: Option<String>,
    pub(crate) email: Option<String>,
    pub(crate) user: Option<String>,
}

fn no_settings(settings: &Serde<Map<String, Value>>) -> bool {
    settings.is_empty()
}

/// The accounts of `config`, each as it is listed.
pub(crate) fn rows(
    config: &MailConfig,
    catalog: &BackendCatalog,
    host: &dyn ServiceHost,
) -> Vec<Row> {
    config
        .accounts
        .iter()
        .map(|(name, account)| {
            let entry = catalog.get(&account.backend);
            let info = entry.map(|e| &e.info);
            let backend_title = info
                .map(|i| i.title.clone())
                .unwrap_or_else(|| account.backend.clone());
            let clean = redacted_settings(info, &account.settings);
            let has_secret = account.id.is_some() || account.password_env.is_some();
            let details = entry
                .and_then(|e| {
                    e.validate(
                        ValidateRequest::new(
                            Value::Object(account.settings.clone()).to_string(),
                            has_secret,
                        ),
                        host,
                    )
                    .ok()
                })
                .map(|p| p.details)
                .filter(|d| !d.is_empty())
                .unwrap_or_else(|| {
                    clean
                        .values()
                        .filter_map(|v| v.as_str().filter(|text| *text != SECRET_PLACEHOLDER))
                        .map(str::to_owned)
                        .take(3)
                        .collect()
                });
            Row {
                name: name.clone(),
                backend: account.backend.clone(),
                backend_title,
                state: state_of(account, catalog, host),
                details,
                server: clean
                    .get("server")
                    .and_then(Value::as_str)
                    .map(str::to_owned),
                email: clean
                    .get("email")
                    .and_then(Value::as_str)
                    .map(str::to_owned),
                user: clean.get("user").and_then(Value::as_str).map(str::to_owned),
                settings: Serde::from(clean),
            }
        })
        .collect()
}

/// The `mail_backend` providers on offer, as `mail/accounts` lists them.
pub(crate) fn backends(catalog: &BackendCatalog) -> Vec<BackendInfo> {
    catalog.list().into_iter().cloned().collect()
}
