//! `usage/read`: an account's allowances asked of its provider now, for an account that has run no session here, so the Usage view
//! lists every account and shows what its provider can report without one. A provider that learns them only while a turn runs
//! answers that it reports none yet. The row of an API key, or of the login a harness keeps for itself, also carries the tokens this
//! host recorded for it, which no provider call is needed for.

use std::collections::BTreeMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use coqui_acp_api::{HARNESS_LOGIN, LOCAL_ACCOUNT};
use serde_json::Value;

use super::accounts::Accounts;
use super::accounts_rows::{Details, UsageAnswer, UsageParams, UsageRow};
use super::params::{read, reply};
use super::typed_wire::Typed;
use super::{NOT_FOUND, REFUSED};
use crate::accounts::matching::Catalogs;
use crate::config::AccountConfig;
use crate::kind::Login;
use crate::options::limits::Endpoints;

/// How long an answer stands, so a view that is opened again and again does not start the provider's program each time.
const KEEP: Duration = Duration::from_secs(60);

/// Cached per-account allowance readings (`home_dir\0usage_id -> (fetched_at, row)`), owned by [`super::Control`].
#[derive(Debug, Default)]
pub(super) struct Cache(Mutex<BTreeMap<String, (Instant, UsageRow)>>);

/// `usage/read` `{"account", "harness"?, "refresh"?}` (the account's name) -> `{"account": row}` with the row `usage/limits` lists. `local` is
/// the login of each harness that has one, so it takes the `harness` it is read for; any other account's harness is its own.
pub(super) fn call(
    accounts: &Accounts,
    log: Option<&crate::usage_log::UsageLog>,
    book: Option<&crate::run::seats::SeatBook>,
    cache: &Cache,
    params: &Value,
) -> Result<Value, (i32, String)> {
    let UsageParams {
        account: name,
        harness,
        refresh,
    } = read("usage/read", params)?;
    let name = name.as_str();
    let config = accounts.config()?;
    let account = if name == LOCAL_ACCOUNT {
        let harness = harness.as_deref().ok_or_else(|| {
            super::bad(
                "harness is missing: local is the login of each harness that has one, so say whose",
            )
        })?;
        let catalogs = Catalogs::new(&config);
        if catalogs.local_kind(harness).is_none() {
            let why = if let Some(Login::SignedOut(reason)) = catalogs.login(harness) {
                format!(
                    "nobody is signed in to {harness} on this computer ({reason}), so it has no account {name}"
                )
            } else {
                format!("{harness} has no login of its own to offer as the account {name}")
            };
            return Err((NOT_FOUND, why));
        }
        AccountConfig::local(harness)
    } else {
        config
            .accounts
            .get(name)
            .cloned()
            .ok_or_else(|| (NOT_FOUND, format!("no account called {name}")))?
    };
    let kind = Catalogs::new(&config).kind(&account);
    let id = Some((
        account.usage_id(),
        records_tokens(&account.kind, kind.as_ref()),
    ));
    // A figure read by another route than the account has now is not answered from the cache, and neither is an account whose
    // route cannot be used.
    let way = crate::network::routes::account_way(&account.id)
        .map_err(|failure| (REFUSED, failure.to_string()))?;
    let key = format!(
        "{}\0{}\0{}",
        accounts.home_dir().display(),
        account.usage_id(),
        way.mark()
    );
    let login = crate::run::seats::account_login(name, &account);
    let shared_failed = book
        .and_then(|book| book.reading(&login))
        .is_some_and(|last| last.why.is_some());
    // The app keeps its last figures when a refresh returns an error. Invalidate this cache when another process reports a
    // failure too, so the app gets the reason instead of treating the cached figures as current.
    let held = if refresh == Some(true) || shared_failed {
        if let Ok(mut held) = cache.0.lock() {
            held.remove(&key);
        }
        None
    } else {
        cache
            .0
            .lock()
            .ok()
            .and_then(|held| held.get(&key).cloned())
            .filter(|(at, _)| at.elapsed() < KEEP)
    };
    let provider = crate::accounts::matching::Catalogs::new(&config)
        .made(&account.kind)
        .map(|(made, _)| made.harness.unwrap_or(made.provider))
        .or_else(|| super::canonical_usage_provider(Some(&config), &account.usage_id()));
    let store = crate::accounts::Accounts::open(&config, accounts.home_dir())
        .map_err(|error| (REFUSED, error.to_string()))?;
    // The list has its own keeping, so it is read beside the figures and never kept with them; the figures wait for it no longer
    // than a listing of accounts does.
    let listing =
        crate::options::start_listings(&config, &store, &[(name.to_owned(), account.clone())]);
    let row = if let Some((_, held)) = held {
        held
    } else {
        let ask = || {
            way.run(&account.id, || {
                crate::options::usage_report_for(
                    &config,
                    (name, &account),
                    &store,
                    &Endpoints::default(),
                )
            })
        };
        let read = match book {
            Some(book) => book.ask_usage(&login, true, ask),
            None => ask(),
        }
        .map_err(|why| (REFUSED, why))?;
        if let Some(log) = log {
            log.note_report(
                &account.usage_id(),
                provider.as_deref(),
                &read.report,
                crate::usage_splice::unix_now(),
            );
        }
        let keep = read.keep;
        let row = UsageRow {
            report: read.report,
            details: read.account.map(|details| Details {
                label: details.label,
                plan: details.plan,
            }),
            provider: None,
            models: None,
            through_canoa: None,
        };
        if keep && let Ok(mut held) = cache.0.lock() {
            held.insert(key, (Instant::now(), row.clone()));
        }
        row
    };
    let now = crate::usage_splice::unix_now();
    let mut row = row;
    if row.report.buckets.is_empty() && kind.is_some_and(|kind| kind.key) {
        row.through_canoa = Some(
            crate::run::spending::Recent::read(accounts.home_dir(), now)
                .account(&account.usage_id()),
        );
    }
    let mut row = recorded(row, log, id.as_ref());
    row.provider = provider;
    row.models = listing
        .wait()
        .first()
        .map(|listed| Typed(crate::model_families::of(listed, Some(&row.report), now)));
    Ok(reply(&UsageAnswer { account: &row }))
}

/// Whether a row of an account of kind `id` also shows the tokens the host recorded for it: a key (its kind says `key`), which has
/// no plan to read, and the login a harness keeps for itself, whose plan the host does not hold.
fn records_tokens(id: &str, kind: Option<&coqui_acp_api::AccountKindInfo>) -> bool {
    kind.is_some_and(|kind| kind.key) || id == HARNESS_LOGIN
}

/// `row` with the buckets of the tokens the usage log holds for the account `id` added, as their own source. A row the
/// provider called not offered becomes one with only those buckets: what Canoa recorded is something to show even where the
/// provider reports nothing.
fn recorded(
    mut row: UsageRow,
    log: Option<&crate::usage_log::UsageLog>,
    id: Option<&(String, bool)>,
) -> UsageRow {
    let (Some(log), Some((id, true))) = (log, id) else {
        return row;
    };
    let now = crate::usage_splice::unix_now();
    let added = log.recorded_buckets(id, now);
    if added.is_empty() {
        return row;
    }
    let report = &mut row.report;
    report.supported = true;
    report.unsupported_because = None;
    report.account.get_or_insert_with(|| id.clone());
    report.observed_at = report.observed_at.max(now);
    report.buckets.extend(added);
    row
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_kind_with_the_key_flag_and_no_suffix_is_a_key() {
        let kind =
            coqui_acp_api::AccountKindInfo::new("service-credential", "Service key").key(true);
        assert!(records_tokens(&kind.id, Some(&kind)));
    }

    #[test]
    fn a_suffix_without_the_key_flag_is_not_a_key() {
        let kind = coqui_acp_api::AccountKindInfo::new("service-api-key", "Service sign-in");
        assert!(!records_tokens(&kind.id, Some(&kind)));
        assert!(!records_tokens("service-api-key", None));
    }

    #[test]
    fn a_keys_row_gains_the_tokens_recorded_for_it_and_no_other_account_does() {
        let dir = crate::test_isolation::temp_dir()
            .join(format!("canoa-usage-read-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let now = crate::usage_splice::unix_now();
        let log = crate::usage_log::UsageLog::open(dir.clone(), 400, now);
        let mut spend = coqui_acp_api::Spend::new("s1");
        spend.input = 300;
        spend.output = 50;
        log.record(
            &crate::usage_log::Turn {
                account: "id-key",
                harness: "claude",
                session: "s1",
                parent: None,
                model: Some("opus"),
                profile: None,
                role: None,
            },
            &spend,
            now,
        );
        let off = UsageRow {
            report: coqui_acp_api::UsageReport::unsupported("billed by use"),
            details: None,
            provider: None,
            models: None,
            through_canoa: None,
        };
        let key = Some(("id-key".to_owned(), true));
        let row = recorded(off.clone(), Some(&log), key.as_ref());
        assert!(row.report.supported, "{row:?}");
        assert!(row.report.unsupported_because.is_none(), "{row:?}");
        assert_eq!(row.report.buckets[0].id, "recorded_today", "{row:?}");
        assert_eq!(row.report.buckets[0].used, Some(350), "{row:?}");

        let login = Some(("id-key".to_owned(), false));
        assert_eq!(recorded(off.clone(), Some(&log), login.as_ref()), off);
        let none = Some(("id-none".to_owned(), true));
        assert_eq!(recorded(off.clone(), Some(&log), none.as_ref()), off);
        assert_eq!(recorded(off.clone(), None, key.as_ref()), off);
        // A key and the login a harness keeps for itself have their recorded tokens shown; a plan login's limits are its own.
        assert!(records_tokens(HARNESS_LOGIN, None));
        assert!(!records_tokens("claude-login", None));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn usage_cache_is_scoped_per_control_cache_instance() {
        let first = Cache::default();
        let second = Cache::default();
        first.0.lock().expect("lock").insert(
            "k".to_owned(),
            (
                Instant::now(),
                UsageRow {
                    report: coqui_acp_api::UsageReport::new(),
                    details: None,
                    provider: None,
                    models: None,
                    through_canoa: None,
                },
            ),
        );
        assert!(first.0.lock().expect("lock").contains_key("k"));
        assert!(!second.0.lock().expect("lock").contains_key("k"));
    }
}
