//! An account's plan limits, read with the account's own credential and no session: the harness's account provider is given the
//! account's grant and answers the windows the plan has used. Claude's and Codex's ask their service; Grok's asks its program,
//! which may renew the login meanwhile, so the account is held while it runs; Pi's answers that it offers none.
//!
//! The credential leaves the host in one request: the account provider's own, to the provider's own endpoint (Claude's OAuth
//! API, the ChatGPT backend or the account's `chatgpt_base_url`). A login whose access token has expired is renewed through the
//! account provider's `renew`, stored as any renewal is, and read once more.

use alloc::string::{String, ToString};
use core::sync::atomic::Ordering;

use coqui_acp_api::guatiao::library::{Object, ProviderError};
use coqui_acp_api::guatiao::{Secret, Status};
use coqui_acp_api::{
    AccountGrant, AccountKeeper, AccountProvider, AccountRenewal, AccountUsage, AccountUsageQuery,
    CacheLifetime, ProcessSpawner, RenewRequest, SecretBytes, UsageReport,
};
use coqui_acp_harness::LocalSpawner;

use crate::accounts::{NoAccounts, Refusal};
use crate::config::AccountConfig;
use crate::kind;

/// Where each reader sends its request in place of the provider's own address, for a test's stand-in: the account provider's
/// `usage_endpoint`, by the harness it serves. The credential is sent there.
#[derive(Clone, Debug, Default)]
pub(crate) struct Endpoints(alloc::collections::BTreeMap<String, String>);

impl Endpoints {
    /// These endpoints and `endpoint` for the account provider of `harness`.
    #[cfg(test)]
    pub(crate) fn with(mut self, harness: &str, endpoint: impl Into<String>) -> Self {
        self.0.insert(harness.to_owned(), endpoint.into());
        self
    }

    /// Whether no reader is sent anywhere but where its provider sends it.
    pub(crate) fn is_default(&self) -> bool {
        self.0.is_empty()
    }

    /// The `usage_endpoint` an account provider of `harness` is configured with, when one is named.
    pub(crate) fn of(&self, harness: &str) -> Option<&str> {
        self.0.get(harness).map(String::as_str)
    }
}

/// The limits of the account `name`, read by the account provider of its harness; a harness with none reports none.
pub(super) fn read(
    built: &kind::Harness,
    name: &str,
    account: &AccountConfig,
) -> Result<UsageReport, String> {
    // An account a maker made is read by the maker, whichever harness it is read through; any other by its harness's provider.
    let provider = match built.makers().for_kind(&account.kind) {
        Some(maker) => maker.provider(),
        None => match built.account_provider() {
            Ok(provider) => alloc::sync::Arc::clone(provider),
            Err(_) => {
                return Ok(UsageReport::unsupported(
                    "this account's provider reads no plan limits: it has no account provider",
                ));
            }
        },
    };
    read_account(built, &provider, name, account)
}

fn read_account(
    built: &kind::Harness,
    provider: &alloc::sync::Arc<dyn AccountProvider>,
    name: &str,
    account: &AccountConfig,
) -> Result<UsageReport, String> {
    let stamp = |mut report: UsageReport| {
        report.account.get_or_insert_with(|| account.usage_id());
        if report.observed_at == 0 {
            report.observed_at = crate::usage_splice::unix_now();
        }
        report
    };
    if crate::gateways::for_kind(&account.kind).is_some() {
        return Ok(stamp(UsageReport::unsupported(
            "a model that runs on this computer has no plan limits",
        )));
    }
    if account.kind == coqui_acp_api::HARNESS_LOGIN {
        // The login a program has where it runs holds nothing here: the provider asks the program as it stands.
        let grant = AccountGrant::new(account.id.clone(), coqui_acp_api::HARNESS_LOGIN);
        // Every harness has an account called `local`, which the provider names as it was given: the host names it by its harness.
        // It is asked with the variables the login is read with, and an entry's `login_dir` names its folder to what it starts.
        let query = AccountUsageQuery::new(grant).environment(built.login_environment());
        return provider
            .usage(
                query,
                built.login_spawner(LocalSpawner::new().into_object()),
                NoAccounts.into_object(),
            )
            .map(report_of)
            .map(|mut report| {
                report.account = Some(account.usage_id());
                stamp(report)
            })
            .map_err(|error| why(&error));
    }
    let report = match ask(built, provider, name) {
        Ok(report) => report,
        Err(NoAnswer { ended: true, why }) => {
            renew(built, provider, name)
                .map_err(|failed| format!("{why}; renewing it failed: {failed}"))?;
            ask(built, provider, name).map_err(|error| error.why)?
        }
        Err(error) => return Err(error.why),
    };
    Ok(stamp(report))
}

/// Why an account's usage was not read.
struct NoAnswer {
    /// Whether its login has ended, which renewing it may mend.
    ended: bool,
    why: String,
}

impl From<ProviderError> for NoAnswer {
    fn from(error: ProviderError) -> Self {
        Self {
            ended: error.status == Status::GUATIAO_ERR_GONE,
            why: why(&error),
        }
    }
}

impl From<Refusal> for NoAnswer {
    fn from(refusal: Refusal) -> Self {
        Self {
            ended: false,
            why: refusal.client_reason(),
        }
    }
}

/// What the account provider reports for the account `name`: its plan's windows, or that it offers none for the kind. A provider
/// that asks its service is given the login and no more. One that starts its program is asked again with the account held, so a
/// login the program renews is kept; while a session here runs on the account, that session keeps it.
fn ask(
    built: &kind::Harness,
    provider: &alloc::sync::Arc<dyn AccountProvider>,
    name: &str,
) -> Result<UsageReport, NoAnswer> {
    let grant = built.read_account(name)?;
    let files = || {
        match &grant.state_dir {
            Some(dir) => LocalSpawner::new().files(dir),
            None => LocalSpawner::new(),
        }
        .into_object()
    };
    let query = |grant: &AccountGrant| AccountUsageQuery::new(grant.clone());
    let (reading, asked) = super::no_programs::no_programs(files());
    let answer = provider.usage(query(&grant), reading, NoAccounts.into_object());
    if !asked.load(Ordering::SeqCst) {
        return Ok(report_of(answer?));
    }
    let answer = match built.hold_account(name, "usage", false) {
        Ok(held) => {
            let connection = built.connection(None, Some(&held), CacheLifetime::Default);
            provider.usage(
                query(&held.provider_grant()),
                connection.spawner,
                held.keeper(built.plain_source()),
            )
        }
        Err(Refusal::InUse(_)) if built.in_a_session(&grant.id) => {
            provider.usage(query(&grant), files(), NoAccounts.into_object())
        }
        Err(refusal) => return Err(refusal.into()),
    };
    Ok(report_of(answer?))
}

fn report_of(usage: AccountUsage) -> UsageReport {
    let mut report = UsageReport::new();
    report.supported = usage.supported;
    report.unsupported_because = usage.unsupported_because;
    report.sources = usage.sources;
    report.account = usage.account;
    report.revision = usage.revision;
    report.observed_at = usage.observed_at;
    report.buckets = usage.buckets;
    report
}

fn why(error: &ProviderError) -> String {
    let message = error.message();
    if message.is_empty() {
        "the provider gave no reason".to_string()
    } else {
        message.to_string()
    }
}

/// Where a login lives in the account's directory, for the kinds whose provider renews it by looking at that directory: the
/// credential holding the file's text, and the file's name, as the agent's description provider says.
pub(crate) fn login_file(harness: &str, kind: &str) -> Option<canoa::vendor::LoginFile> {
    crate::vendors::behave(harness, |vendor| vendor.login_file(kind.to_owned()))
        .and_then(Result::ok)
        .flatten()
}

/// Renews the login through the account provider and stores what it made. It holds the account while it does, so a connection
/// that holds it (and watches it itself) refuses this. The account provider looks at the account's directory and never fills it
/// from the grant, so the stored login is written there first, and goes when the account is given back.
fn renew(
    built: &kind::Harness,
    provider: &alloc::sync::Arc<dyn AccountProvider>,
    name: &str,
) -> Result<(), String> {
    let held = built
        .hold_account(name, "usage", false)
        .map_err(|refusal| refusal.client_reason())?;
    if let Some(copies) = held.copies() {
        return copies.renew();
    }
    let grant = held.provider_grant();
    // The harness a call is read through is the one whose provider made an own kind, so it is the one that knows where that login lives.
    if let Some(login) = login_file(built.id(), &grant.kind) {
        let (key, file) = (login.key.as_str(), login.file.as_str());
        let text = grant
            .credentials
            .expose()
            .get(key)
            .ok_or_else(|| "the account holds no login to renew".to_string())?;
        let files: Object<dyn ProcessSpawner> = held.spawner(|_| {});
        files
            .write_file(
                file,
                Secret::new(SecretBytes::new(text.as_bytes().to_vec())),
                true,
            )
            .map_err(|error| why(&error))?;
    }
    let connection = built.connection(None, Some(&held), CacheLifetime::Default);
    let report = provider
        .renew(RenewRequest::new(grant.clone()), connection.spawner)
        .map_err(|error| why(&error))?;
    let Some(credentials) = report.credentials else {
        return Err(report
            .not_renewed_because
            .unwrap_or_else(|| "nothing was renewed".to_string()));
    };
    let mut renewal = AccountRenewal::new(
        grant.id.clone(),
        grant.revision,
        1,
        credentials.expose().clone(),
    );
    renewal.expires_at = report.expires_at;
    held.keeper(built.plain_source())
        .renewed(renewal)
        .map_err(|error| why(&error))
}

#[cfg(test)]
mod tests;
