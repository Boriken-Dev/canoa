//! Signing in: a provider's login method run in a directory of its own, its prompts relayed to whoever is signing in.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "directories and flags are std's"
)]

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::{cell::RefCell, fmt};

use coqui_acp_api::guatiao::library::ProviderError;
use coqui_acp_api::guatiao::schema::{SchemaRef, inline_refs};
use coqui_acp_api::guatiao::{Status, Value};
use coqui_acp_api::{
    AccountGrant, AccountProvider, Credentials, LoginAnswer, LoginForm, LoginOutcome,
    LoginPrompter, LoginRequest, OpenUrl, ProcessSpawner,
};
use coqui_acp_harness::LocalSpawner;

use super::Accounts;
use super::commands::Signing;
use super::spawner::{ChosenRoute, Routed};
use crate::config::Settings;

/// What a person signing in sees and answers. The command line implements it with a terminal, and an application hosting
/// the library with its own: one that cannot take a typed answer says so, and the sign-in that needs one is refused.
pub(crate) trait Interaction: Send + Sync {
    /// A line of what the sign-in is doing.
    fn say(&self, text: &str);

    /// A page to open, with the code to confirm there when there is one.
    fn open_url(&self, open: &OpenUrl);

    /// The answers to a form, the secret ones apart; the reason when this front cannot ask.
    fn ask(&self, form: &LoginForm) -> Result<LoginAnswer, String>;

    /// Whether the person has cancelled.
    fn cancelled(&self) -> bool;
}

struct Prompter(Arc<dyn Interaction>);

impl LoginPrompter for Prompter {
    fn say(&self, text: &str) -> Result<(), ProviderError> {
        if self.0.cancelled() {
            return Err(cancelled());
        }
        self.0.say(text);
        Ok(())
    }

    fn open_url(&self, open: OpenUrl) -> Result<(), ProviderError> {
        if self.0.cancelled() {
            return Err(cancelled());
        }
        self.0.open_url(&open);
        Ok(())
    }

    fn ask(&self, form: LoginForm) -> Result<LoginAnswer, ProviderError> {
        if self.0.cancelled() {
            return Err(cancelled());
        }
        self.0
            .ask(&form)
            .map_err(|why| ProviderError::new(Status::GUATIAO_ERR_UNSUPPORTED, &why))
    }

    fn cancelled(&self) -> Result<bool, ProviderError> {
        Ok(self.0.cancelled())
    }
}

fn cancelled() -> ProviderError {
    ProviderError::new(Status::GUATIAO_ERR_GONE, "login cancelled")
}

/// Why a sign-in did not produce an account: the words for the person, and how it ended, for the host's log.
#[derive(Debug)]
pub(crate) struct SignInError(pub(crate) String, pub(crate) String);

impl SignInError {
    /// A failure of the host's own, before or around the provider's work.
    pub(crate) fn local(text: impl Into<String>) -> Self {
        Self(text.into(), "failed in the host".to_owned())
    }
}

impl fmt::Display for SignInError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl core::error::Error for SignInError {}

/// Runs `run`, one sign-in, with its start, the forms it asked and its end in the host's log.
fn logged(
    signing: &Signing<'_>,
    method: &str,
    interaction: Arc<dyn Interaction>,
    run: impl FnOnce(Arc<dyn Interaction>) -> Result<LoginOutcome, SignInError>,
) -> Result<LoginOutcome, SignInError> {
    let what = describe(signing, method);
    tracing::info!("sign-in of {what} started by {method}");
    let asked = Arc::new(Asked {
        inner: interaction,
        what: what.clone(),
        forms: AtomicUsize::new(0),
    });
    let result = run(asked.clone());
    match &result {
        Ok(outcome) => tracing::info!(
            "sign-in of {what} ended with a {} account after {} forms",
            outcome.kind,
            asked.forms.load(Ordering::Relaxed)
        ),
        Err(error) => tracing::info!(
            "sign-in of {what} ended without an account ({}) after {} forms",
            if asked.cancelled() {
                "cancelled"
            } else {
                error.1.as_str()
            },
            asked.forms.load(Ordering::Relaxed)
        ),
    }
    result
}

/// Names the sign-in in the log: the account kind it makes, and the account when it signs in to one again.
fn describe(signing: &Signing<'_>, method: &str) -> String {
    if let Some((_, account)) = signing.account {
        return format!("the {} account {}", account.kind, account.id);
    }
    let made = |provider: &dyn AccountProvider| {
        provider.offers().ok().and_then(|offered| {
            offered
                .logins
                .iter()
                .find(|each| each.id == method)
                .map(|each| each.produces.clone())
        })
    };
    let kind = made(signing.provider)
        .or_else(|| {
            signing
                .makers
                .login_provider(method)
                .and_then(|other| made(&*other))
        })
        .unwrap_or_else(|| "an unlisted kind".to_owned());
    format!("a new {kind} account")
}

/// What a sign-in asked its front, counted and logged by number: a form asked again is a refused attempt, and the text of
/// neither the form nor its answer is logged.
struct Asked {
    inner: Arc<dyn Interaction>,
    what: String,
    forms: AtomicUsize,
}

impl Interaction for Asked {
    fn say(&self, text: &str) {
        self.inner.say(text);
    }

    fn open_url(&self, open: &OpenUrl) {
        self.inner.open_url(open);
    }

    fn ask(&self, form: &LoginForm) -> Result<LoginAnswer, String> {
        let number = self.forms.fetch_add(1, Ordering::Relaxed) + 1;
        if number > 1 {
            tracing::info!(
                "sign-in of {} asked a form again (form {number})",
                self.what
            );
        }
        self.inner.ask(form)
    }

    fn cancelled(&self) -> bool {
        self.inner.cancelled()
    }
}

/// Runs the login `method` of the account provider `provider` with `inputs`, relaying its prompts to `interaction`. The provider works in a
/// directory made for this sign-in, which is removed however it ended.
pub(crate) fn sign_in(
    accounts: &Accounts,
    signing: &Signing<'_>,
    method: &str,
    inputs: &serde_json::Map<String, serde_json::Value>,
    interaction: Arc<dyn Interaction>,
    timeout_ms: Option<u64>,
) -> Result<LoginOutcome, SignInError> {
    logged(signing, method, interaction, |interaction| {
        let provider = signing.provider;
        // A kind a gateway serves is made by the account provider of the library that offers the gateway, not by the harness's own.
        let own = provider
            .offers()
            .is_ok_and(|offered| offered.logins.iter().any(|each| each.id == method));
        let included = if own {
            None
        } else {
            signing.makers.login_provider(method)
        };
        let provider: &dyn AccountProvider = included.as_deref().unwrap_or(provider);
        // The directory goes when this returns, however the sign-in ended.
        let dir = accounts
            .login_dir()
            .map_err(|error| SignInError::local(error.to_string()))?;
        let call = |chosen: Option<ChosenRoute>| {
            run(
                provider,
                method,
                inputs,
                dir.path(),
                interaction,
                timeout_ms,
                chosen,
            )
        };
        let Some((config, account)) = signing.account else {
            return call(None);
        };
        let route = account.route.as_deref();
        let resolved = route
            .map(|id| crate::network::routes::sign_in_route(config, id, &account.id))
            .transpose()
            .map_err(SignInError::local)?;
        // A provider that signs in by itself presents the certificate; only a program it starts cannot be given one.
        let chosen = resolved.as_ref().zip(route).map(|(resolved, id)| ChosenRoute {
            unwritable: matches!(
                resolved.settings.client_certificate,
                canoa::network::ClientCertificate::File(_)
            )
            .then(|| {
                format!(
                    "route {id} presents a client certificate, which the program this sign-in starts cannot be given"
                )
            }),
        });
        let mut grant = AccountGrant::new(&account.id, &account.kind);
        if let Some(settings) = &account.settings {
            grant.settings = Value::from(settings.as_map().clone());
        }
        let previous = ACCOUNT.replace(Some((grant, account.route.clone())));
        let _restore = Restore(previous);
        if let Some(resolved) = resolved {
            canoa::network::Network::within(Arc::clone(&resolved.network), || call(chosen))
        } else {
            call(None)
        }
    })
}

thread_local! {
    /// The stored account for a repeat sign-in: the provider's login request carries its settings, and neither its id nor its route.
    static ACCOUNT: RefCell<Option<(AccountGrant, Option<String>)>> = const { RefCell::new(None) };
}

struct Restore(Option<(AccountGrant, Option<String>)>);

impl Drop for Restore {
    fn drop(&mut self) {
        ACCOUNT.replace(self.0.take());
    }
}

pub(super) fn account() -> Option<(AccountGrant, Option<String>)> {
    ACCOUNT.with_borrow(Clone::clone)
}

fn run(
    provider: &dyn AccountProvider,
    method: &str,
    inputs: &serde_json::Map<String, serde_json::Value>,
    dir: &std::path::Path,
    interaction: Arc<dyn Interaction>,
    timeout_ms: Option<u64>,
    chosen: Option<ChosenRoute>,
) -> Result<LoginOutcome, SignInError> {
    let dir_text = dir.to_string_lossy().into_owned();
    let mut request = LoginRequest::new(method, dir_text.clone()).inputs(Value::from(
        Settings::from_json(inputs)
            .map_err(SignInError::local)?
            .into_map(),
    ));
    if let Some((stored, _)) = account() {
        request = request.settings(stored.settings);
    }
    if let Some(ms) = timeout_ms {
        request = request.timeout_ms(ms);
    }
    // The network in force now, on this thread: a provider that starts its program from another thread still gets it.
    let spawner = Routed::new(
        LocalSpawner::new().files(&dir_text),
        canoa::network::Network::current(),
        chosen,
    );
    provider
        .login(
            request,
            spawner.into_object(),
            Prompter(interaction).into_object(),
        )
        .map_err(|error| {
            let why = error.message();
            // The log names the refusal's status and whether it ran out of time, never the provider's words, which may quote
            // what the person typed.
            let ended = if why.to_ascii_lowercase().contains("timed out") {
                "timed out".to_owned()
            } else {
                format!("refused with {:?}", error.status)
            };
            SignInError(
                if why.is_empty() {
                    format!("the sign-in failed ({:?})", error.status)
                } else {
                    why.to_owned()
                },
                ended,
            )
        })
}

/// The fields of a form's schema: key, title, and whether it is a secret.
pub(crate) fn form_fields(form: &LoginForm) -> Vec<(String, String, bool)> {
    let Ok(schema) = inline_refs(&form.schema) else {
        return Vec::new();
    };
    let secrets = crate::forms::Doc::new(schema.clone()).secrets();
    let Some(schema) = SchemaRef::new(&schema) else {
        return Vec::new();
    };
    schema
        .fields()
        .map(|field| {
            let title = field.title();
            (
                field.key().to_owned(),
                if title.is_empty() { field.key() } else { title }.to_owned(),
                secrets.contains(field.key()),
            )
        })
        .collect()
}

/// Answers a form from `read`, which is given each field's title and whether it is a secret and answers its text.
pub(crate) fn answer_form(
    form: &LoginForm,
    mut read: impl FnMut(&str, bool) -> Result<String, String>,
) -> Result<LoginAnswer, String> {
    let mut values = serde_json::Map::new();
    let mut secrets = Credentials::new();
    for (key, title, secret) in form_fields(form) {
        let text = read(&title, secret)?;
        if secret {
            secrets.insert(key, text);
        } else {
            values.insert(key, serde_json::Value::String(text));
        }
    }
    let values = Value::from(Settings::from_json(&values)?.into_map());
    Ok(LoginAnswer::new(values, secrets))
}

#[cfg(test)]
#[path = "login_tests.rs"]
mod login_tests;
