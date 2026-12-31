//! Pools on the control channel, the owner's alone: `pools/list`, `pools/set` and `pools/remove`. A pool is a name for accounts that
//! provide one credential standard, written as `[host.pools.NAME]`; the host's own `any-<standard>` pools are listed beside them
//! and are in no file.

use serde_json::Value;

use super::accounts::Accounts;
use super::params::{Refusal, read, refusal, reply};
use super::pools_rows::{
    PoolList, PoolMade, PoolRow, PoolTurn, RemoveParams, Removed, SetAnswer, SetParams, SingleTurn,
    SkippedRow, Turn, TurnParams,
};
use super::{BAD_PARAMS, NOT_FOUND, REFUSED};
use crate::accounts::commands;
use crate::accounts::matching::Catalogs;
use crate::config::{Config, EntryKind, PoolConfig, PoolIssue};
use crate::options::limits::Endpoints;
use crate::pools::{self, gather, policy};
use coqui_acp_pool::Ask;
use coqui_acp_pool::accounts::{AccountPool, automatic_standard};

/// A pool as the control channel says it.
fn pool_row(pool: &AccountPool) -> PoolRow {
    PoolRow {
        name: pool.name.clone(),
        standard: pool.standard.clone(),
        automatic: pool.automatic,
        accounts: pool.accounts.clone(),
    }
}

/// `pools/list` `{}`: every pool, the person's own in the file's order and then the host's `any-<standard>` that hold two or more
/// accounts, each with its standard and its accounts by name.
pub(super) fn list(config: &Config) -> Value {
    let catalogs = Catalogs::new(config);
    reply(&PoolList {
        pools: pools::listed(config, &catalogs)
            .iter()
            .map(pool_row)
            .collect(),
    })
}

/// `pools/set` `{"name", "standard", "accounts", "strategy"?}`: makes the pool `name`, or changes it to hold exactly those accounts, in
/// that order, taken by `strategy` (`round_robin`, `priority`, `headroom` or `least_recent`; `round_robin` when absent). Every account has to provide the standard; one that does not is refused, naming the account, its kind's standards and
/// the pool's. The host reads its pools when it starts, so the answer says it has to start again.
pub(super) fn set(
    own: &dyn canoa::config_store::ConfigStore,
    config: &Config,
    params: &Value,
) -> Result<Value, Refusal> {
    let SetParams {
        name,
        standard,
        accounts: members,
        strategy,
    } = read("pools/set", params)?;
    let name = name.as_str();
    let strategies = match strategy {
        None => coqui_acp_pool::Strategy::RoundRobin.into(),
        Some(text) => text
            .parse::<coqui_acp_pool::Strategies>()
            .map_err(|error| (BAD_PARAMS, error.to_string()))?,
    };
    coqui_acp_pool::check_strategies(strategies.as_slice())
        .map_err(|issue| (BAD_PARAMS, issue.to_string()))?;
    let pool = PoolConfig {
        standard,
        accounts: members,
        strategies,
    };
    if let Err(issue) = pool.validate(name, &config.accounts) {
        return Err(match issue {
            PoolIssue::InvalidLabel { .. } | PoolIssue::InvalidStandard => {
                (BAD_PARAMS, issue.to_string())
            }
            PoolIssue::NameTaken(name) => (
                REFUSED,
                format!(
                    "the name {name} is an account's, and a pool and an account do not share one"
                ),
            ),
            PoolIssue::AutomaticPool(_) => (REFUSED, issue.to_string()),
            PoolIssue::UnknownMember(member) => (NOT_FOUND, format!("no account called {member}")),
            PoolIssue::DuplicateMember(member) => (BAD_PARAMS, format!("{member} is listed twice")),
            other => (BAD_PARAMS, other.to_string()),
        });
    }
    let catalogs = Catalogs::new(config);
    pools::check_one(config, &catalogs, name, &pool).map_err(|why| (REFUSED, why))?;
    commands::set_pool(own, name, &pool).map_err(|failed| refusal(&failed))?;
    Ok(reply(&SetAnswer {
        pool: PoolMade {
            name: name.to_owned(),
            standard: pool.standard.clone(),
            automatic: false,
            accounts: pool.accounts.clone(),
            strategy: pool.strategies.to_string(),
        },
        restart: false,
    }))
}

/// `pools/remove` `{"name"}`: takes the pool out of canoa.cfg. An entry that offers it has to stop first; the accounts in it are
/// not touched.
pub(super) fn remove(
    own: &dyn canoa::config_store::ConfigStore,
    config: &Config,
    params: &Value,
) -> Result<Value, Refusal> {
    let RemoveParams { name } = read("pools/remove", params)?;
    let name = name.as_str();
    if automatic_standard(name).is_some() {
        return Err((
            REFUSED,
            format!(
                "{name} is the host's own pool of that standard: it is in no file, and goes when no account provides the standard"
            ),
        ));
    }
    if !config.pools.contains_key(name) {
        return Err((NOT_FOUND, format!("no pool called {name}")));
    }
    if let Some(entry) = config.entries.iter().find(|entry| {
        matches!(&entry.kind, EntryKind::Harness { accounts, .. } if accounts.iter().any(|offered| offered == name))
    }) {
        return Err((
            REFUSED,
            format!(
                "entry {} offers {name}: take it out of that entry's accounts first",
                entry.name
            ),
        ));
    }
    commands::remove_table(own, &["host", "pools"], name, "pools/set")
        .map_err(|failed| refusal(&failed))?;
    Ok(reply(&Removed {
        removed: true,
        restart: false,
    }))
}

/// What one account of a turn's pool was left out for.
fn left_out(skipped: &[coqui_acp_pool::Skipped]) -> Vec<SkippedRow> {
    skipped
        .iter()
        .map(|each| {
            let why = match each.reason.until() {
                Some(at) => format!("{}; it refills at unix time {at}", each.reason.text()),
                None => each.reason.text(),
            };
            SkippedRow {
                account: each.member.clone(),
                why,
            }
        })
        .collect()
}

/// `pools/turn` `{"entry", "account", "model"?, "current"?, "idle_seconds"?, "lifetime"?, "limited"?}`: which account the next turn of
/// a session runs on. `account` is what the session was started on: a pool, whose accounts are taken in turn, or one account.
/// `current` is the account the session runs on now, `idle_seconds` how long ago its last turn ended (absent for one that has not
/// started a turn), `lifetime` the session's prompt cache (`default`, `off`, `short` or `long`) and `limited` what the client heard
/// of a limit: `[{"account", "resets_at"?}]`.
///
/// For a pool the answer is `{"pool", "account", "moved", "why", "left"?, "skipped"}`: `why` is `start`, `kept` (the cache is warm),
/// `in_turn` (it lapsed, so the turn is the next account's) or `exhausted` (the account it ran on has nothing left, which `left`
/// says); `skipped` lists the accounts that could not take it and why. With none left it is refused, saying when the soonest
/// allowance refills. For one account the answer is never a move: `{"pool": null, "account", "moved": false, "exhausted", "left"?,
/// "alternatives"}`, whose `alternatives` are the entry's other accounts that could take the session, for the person to be offered.
pub(super) fn turn_with(
    accounts: &Accounts,
    params: &Value,
    endpoints: &Endpoints,
) -> Result<Value, Refusal> {
    let TurnParams {
        entry,
        account: choice,
        model,
        current,
        idle_seconds,
        lifetime,
        limited,
    } = read("pools/turn", params)?;
    let (entry, choice) = (entry.as_str(), choice.as_str());
    let (model, current) = (model.as_deref(), current.as_deref());
    let lifetime = match lifetime.as_deref() {
        None => coqui_acp_api::CacheLifetime::Default,
        Some(name) => crate::config::cache_lifetime_named(name).ok_or((
            BAD_PARAMS,
            "lifetime is default, off, short or long".to_owned(),
        ))?,
    };
    let idle = idle_seconds.map(std::time::Duration::from_secs);
    let hits: Vec<gather::Hit> = limited
        .into_iter()
        .flatten()
        .map(|hit| (hit.account, hit.resets_at))
        .collect();
    let config = accounts.config()?;
    let Some(source) = config.entry(entry) else {
        return Err((NOT_FOUND, format!("this host has no entry {entry}")));
    };
    let store = crate::accounts::Accounts::open(&config, accounts.home_dir())
        .map_err(|error| (REFUSED, error.to_string()))?;
    let built = crate::options::harness_of(
        source,
        crate::makers::Makers::of(&config),
        &config.extensions,
    )
    .map_err(|why| (REFUSED, why))?;
    let built = crate::options::offering(&config, source, built, &store, true)
        .map_err(|why| (REFUSED, why))?;
    let now = crate::usage_splice::unix_now();
    let mut ask = Ask::new(now).lifetime(lifetime);
    if let Some(current) = current {
        ask = ask.current(current);
    }
    if let Some(model) = model {
        ask = ask.model(model);
    }
    if let Some(idle) = idle {
        ask = ask.idle(idle);
    }
    let Some(pool) = built.pool_named(choice, true) else {
        // One account is never moved by the host: when it has run out, what could take the session in its place is said.
        if built.account_named(choice, true).is_none() {
            return Err((
                NOT_FOUND,
                format!("{entry} offers no account or pool called {choice}"),
            ));
        }
        let own = gather::candidates(
            &config,
            &built,
            &[choice.to_owned()],
            (model, Some(choice)),
            (&hits, endpoints),
            true,
        );
        let held = own.first().and_then(|one| policy::blocker(one, model, now));
        let others: Vec<String> = built
            .offered()
            .iter()
            .map(|(name, ..)| name.clone())
            .filter(|name| name != choice)
            .collect();
        let standings = gather::candidates(
            &config,
            &built,
            &others,
            (model, None),
            (&hits, endpoints),
            true,
        );
        let alternatives: Vec<&str> = others
            .iter()
            .zip(&standings)
            .filter(|(_, each)| {
                each.unavailable.is_none() && policy::blocker(each, model, now).is_none()
            })
            .map(|(name, _)| name.as_str())
            .collect();
        return Ok(reply(&Turn::Single(SingleTurn {
            pool: None,
            account: choice.to_owned(),
            moved: false,
            exhausted: held.is_some(),
            left: held.as_ref().map(coqui_acp_pool::Reason::text),
            refills_at: held.as_ref().and_then(coqui_acp_pool::Reason::until),
            alternatives: if held.is_some() {
                alternatives.into_iter().map(str::to_owned).collect()
            } else {
                Vec::new()
            },
        })));
    };
    let names: Vec<String> = pool
        .usable(true)
        .map(|member| member.name.clone())
        .collect();
    let standings = gather::candidates(
        &config,
        &built,
        &names,
        (model, current),
        (&hits, endpoints),
        true,
    );
    let chosen =
        policy::decide(&pool.name, &names, &standings, &ask).map_err(|why| (REFUSED, why))?;
    Ok(reply(&Turn::Pool(PoolTurn {
        pool: pool.name.clone(),
        account: chosen.member,
        moved: chosen.moved,
        why: chosen.why.name().to_owned(),
        left: chosen.left,
        skipped: left_out(&chosen.skipped),
    })))
}

/// [`turn_with`] against each provider's own endpoints.
pub(super) fn turn(accounts: &Accounts, params: &Value) -> Result<Value, Refusal> {
    turn_with(accounts, params, &Endpoints::default())
}
