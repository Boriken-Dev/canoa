//! What the policy of [`super::policy`] is handed for each account of a pool: whether another connection holds it, whether it lists the
//! model, and what its provider reports of its allowances. What a provider says is kept a little while, so a pool asked at every
//! turn does not start a provider's program for each account each time.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "a cache shared between threads is std's"
)]

use coqui_acp_api::{LOCAL_ACCOUNT, UsageReport};
use coqui_acp_pool::{SharedCache, Standing, Usage};

use crate::config::{AccountConfig, Config};
use crate::kind;
use crate::options::{self, Choices, limits::Endpoints};
use crate::usage_splice::unix_now;

/// How long what a provider listed stands, in seconds.
const LISTED_FOR: i64 = 120;
/// How long what a provider reported of an allowance stands, in seconds.
const REPORTED_FOR: i64 = 60;

/// Process-wide short-lived cache of pool account model listings keyed by `(provider, kind, account_id)`.
static LISTED: SharedCache<Choices> = SharedCache::new(LISTED_FOR);
/// Process-wide short-lived cache of pool account usage reports keyed by `(provider, kind, account_id)`.
#[cfg(not(test))]
static REPORTED: SharedCache<Option<UsageReport>> = SharedCache::new(REPORTED_FOR);
// A test counts the reports its provider is asked for, which a cache the whole test process shares cannot let it: another test
// forgetting or filling it between two reads changes the count. Each test's thread has its own, as each has its own provider.
#[cfg(test)]
thread_local! {
    static REPORTED: SharedCache<Option<UsageReport>> = const { SharedCache::new(REPORTED_FOR) };
}

/// What was last read of the allowances kept under `key` and still stands.
fn report_kept(key: &str) -> Option<Option<UsageReport>> {
    #[cfg(not(test))]
    return REPORTED.get(key, unix_now());
    #[cfg(test)]
    return REPORTED.with(|kept| kept.get(key, unix_now()));
}

/// Keeps what was read of the allowances under `key`.
fn keep_report(key: String, report: Option<UsageReport>) {
    #[cfg(not(test))]
    REPORTED.put(key, report, unix_now());
    #[cfg(test)]
    REPORTED.with(|kept| kept.put(key, report, unix_now()));
}

/// What `name` (an account `info` of the kind of `account`) lists, kept for two minutes when the provider could list.
pub(crate) fn listed(
    config: &Config,
    built: &kind::Harness,
    name: &str,
    account: &AccountConfig,
    any: bool,
) -> Choices {
    let key = format!("{}\0{}\0{}", built.id(), account.id, account.kind);
    if let Some(held) = LISTED.get(&key, unix_now()) {
        return held;
    }
    let choices = options::as_account(config, built, name, any);
    // An old list is asked again the next time.
    if choices.known && choices.stale_because.is_none() {
        LISTED.put(key, choices.clone(), unix_now());
    }
    choices
}

/// Forgets what was listed, once a sign-in or a sign-out may have changed it.
pub(crate) fn forget_lists() {
    let _ = LISTED.forget();
}

/// What the provider of `account` reports of its allowances now, kept for a minute; `None` when it reports none or could not be
/// asked, which leaves the account in the pool. `endpoints` sends the readers to a stand-in in tests.
fn reported(
    config: &Config,
    built: &kind::Harness,
    (name, account): (&str, &AccountConfig),
    endpoints: &Endpoints,
) -> Option<UsageReport> {
    let store = built.accounts_host()?;
    // One account has one allowance, whichever harness or pool asks: it is read once and counts everywhere the account is.
    let key = format!("{}\0{}", account.usage_id(), account.kind);
    let stand_in = !endpoints.is_default();
    // Where the home's readings are at hand (a role's pick, a listing), a reading any process made in the last two minutes
    // serves, and a new one is kept for the others.
    if let Some(book) = crate::run::readings::current() {
        return read_through(&book, config, (name, account), store, endpoints);
    }
    if !stand_in && let Some(held) = report_kept(&key) {
        return held;
    }
    let report = options::usage_report_for(config, (name, account), store, endpoints)
        .ok()
        .map(|read| read.report);
    if !stand_in {
        keep_report(key, report.clone());
    }
    report
}

/// What the account `name` reports of its allowances, from the home's readings of `book` when one is under two minutes old, else
/// read now and kept there for every process of the home, a reading that failed with why.
pub(crate) fn read_through(
    book: &crate::run::seats::SeatBook,
    config: &Config,
    (name, account): (&str, &AccountConfig),
    store: &std::sync::Arc<crate::accounts::Accounts>,
    endpoints: &Endpoints,
) -> Option<UsageReport> {
    let login = crate::run::seats::account_login(name, account);
    match book.ask_usage(&login, false, || {
        options::usage_report_for(config, (name, account), store, endpoints)
    }) {
        Ok(read) => Some(read.report),
        Err(_) => book.reading(&login).and_then(|last| last.report),
    }
}

/// Forgets what was read of the allowances, for a test that changes what its provider reports.
#[cfg(test)]
pub(crate) fn forget_reports() -> usize {
    REPORTED.with(SharedCache::forget)
}

/// What a client heard of an account: a turn a limit refused, and when its limit lets go, when it said.
pub(crate) type Hit = (String, Option<i64>);

/// The accounts `names` of `built`'s entry as standings for a turn on `model`, one for each, in order. The account the session `current`ly runs on is
/// held by that session itself and is not asked what it lists.
pub(crate) fn candidates(
    config: &Config,
    built: &kind::Harness,
    names: &[String],
    (model, current): (Option<&str>, Option<&str>),
    (hits, endpoints): (&[Hit], &Endpoints),
    any: bool,
) -> Vec<Standing> {
    let identified = std::cell::OnceCell::new();
    names
        .iter()
        .map(|name| {
            let mut standing = Standing::new();
            let Some((_, account, info)) = built.account_named(name, any) else {
                standing = standing.unavailable("this entry does not offer it");
                return standing;
            };
            let mine = current == Some(name.as_str());
            if !mine
                && info.rotates
                && name != LOCAL_ACCOUNT
                && built
                    .accounts_host()
                    .is_some_and(|host| host.held(&account.id))
            {
                standing = standing.unavailable("another connection holds it");
                return standing;
            }
            if let (false, Some(model)) = (mine, model) {
                let lists = listed(config, built, name, account, any);
                if let Some(why) = lists.refuses(&format!("account {name:?}"), model)
                    && !crate::vendors::lists_model(
                        crate::profile::hosted::harness_identity(Some(built.id()), ""),
                        lists.models.iter().map(|listed| listed.id.as_str()),
                        model,
                    )
                    && (!info.key
                        || *identified.get_or_init(|| {
                            names.iter().any(|candidate| {
                                built.account_named(candidate, any).is_some_and(
                                    |(_, account, _)| {
                                        listed(config, built, candidate, account, any)
                                            .identifies(model)
                                    },
                                )
                            })
                        }))
                {
                    standing = standing.unavailable(why);
                    return standing;
                }
            }
            if let Some(report) = reported(config, built, (name, account), endpoints) {
                standing = standing.usage(Usage::Known(report));
            }
            if let Some((_, until)) = hits.iter().find(|(hit, _)| hit == name) {
                standing = standing.limited_until(until.unwrap_or(i64::MAX));
            }
            standing
        })
        .collect()
}

#[cfg(test)]
#[path = "gather_tests.rs"]
pub(crate) mod tests;
