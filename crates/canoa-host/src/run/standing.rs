//! How the roles and pools of canoa.cfg stand, for `canoa roles` and `canoa pools`: each member or account with its login, the runs
//! every process of the home has on it, what its last usage reading said and when it was read, and which member a role's next task
//! would go to and why each other would not. Nothing is started that a usage reading does not need.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "paths and shared pointers are std's"
)]

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use coqui_acp_api::{Bucket, Refill, UsageReport};
use coqui_acp_pool::{Ask, NoneLeft, Pool, Reason, Switchboard};
use serde::Serialize;

use super::readings::Last;
use super::seats::{SeatBook, shown_login};
use crate::config::{AccountConfig, Config, EntryKind, RoleConfig, RoleMember};
use crate::control::typed_wire::Typed;
use crate::model_families::AccountModels;
use crate::options::limits::Endpoints;
use crate::roles::switch::{Idle, Mover};
use crate::roles::{self, Gather, MEMORY};

/// One window of a login's allowance, as its last reading said.
#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
pub(crate) struct Window {
    pub(crate) bucket: String,
    pub(crate) label: Option<String>,
    /// Thousandths of it left, when the reading gave figures.
    pub(crate) left_permille: Option<u16>,
    /// What the reading said of it otherwise: `ok`, `warning`, `exhausted` or `unknown`.
    pub(crate) status: String,
    /// When it refills whole, in Unix seconds, when the reading said.
    pub(crate) resets_at: Option<i64>,
}

/// What is known of a login's usage.
#[derive(Serialize, Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Reading {
    /// When it was last read, in Unix seconds by the database's clock; `None` when it never was.
    pub(crate) read_at: Option<i64>,
    /// How old that reading was when this was made, in seconds.
    pub(crate) age_seconds: Option<u64>,
    /// Whether the latest attempt succeeded and its figures are still fresh.
    pub(crate) fresh: bool,
    /// Why the newest reading could not be made.
    pub(crate) failed: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) unsupported_because: Option<String>,
    pub(crate) windows: Vec<Window>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) through_canoa: Option<super::spending::ThroughCanoa>,
}

/// One member of a role.
#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
pub(crate) struct MemberRow {
    pub(crate) id: String,
    pub(crate) agent: String,
    pub(crate) account: Option<String>,
    pub(crate) model: Option<String>,
    pub(crate) priority: i32,
    pub(crate) max_concurrent: Option<u32>,
    /// The login its runs count on.
    pub(crate) login: String,
    /// The runs on that login now, in every process of the home; `None` when the runs' database could not be read.
    pub(crate) runs: Option<u32>,
    /// Whether a task of the role would go to it now.
    pub(crate) serving: bool,
    /// Why it would not: the kind (`Unavailable`, `AtCapacity`, `Refused`, `UsedUp`, `Held`) and the words.
    pub(crate) why_not: Option<WhyNot>,
    /// When its login was last refused a turn, in Unix seconds, while nothing since says that it has room.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) refused_at: Option<i64>,
    /// What kind of limit refused it (`credit`, `rate_limit`, `usage_quota`, ...), when known.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) refused_kind: Option<String>,
    /// The service's own words for the refusal, kept short and without URL queries, when known.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) refused_said: Option<String>,
    pub(crate) usage: Reading,
    /// The model families the member's account offers, when its usage was read.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) models: Option<Typed<AccountModels>>,
}

/// Why a member would not take a task now.
#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
pub(crate) struct WhyNot {
    pub(crate) kind: &'static str,
    pub(crate) text: String,
    /// When it lets go, in Unix seconds, when anything says.
    pub(crate) until: Option<i64>,
}

/// One role.
#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
pub(crate) struct RoleRow {
    pub(crate) name: String,
    pub(crate) strategy: String,
    /// The member a task would go to now; `None` when none has room.
    pub(crate) serving: Option<String>,
    /// When the soonest allowance refills, in Unix seconds, when none has room and an allowance holds one back.
    pub(crate) soonest: Option<i64>,
    pub(crate) members: Vec<MemberRow>,
}

/// One account of a pool.
#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
pub(crate) struct AccountRow {
    pub(crate) name: String,
    pub(crate) login: String,
    pub(crate) runs: Option<u32>,
    pub(crate) usage: Reading,
}

/// One pool.
#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
pub(crate) struct PoolRow {
    pub(crate) name: String,
    pub(crate) standard: String,
    pub(crate) strategy: String,
    pub(crate) accounts: Vec<AccountRow>,
}

/// The name of the kind of `reason`, as the pool's own `Reason` names it.
pub(crate) const fn kind_of(reason: &Reason) -> &'static str {
    match reason {
        Reason::Unavailable(_) => "Unavailable",
        Reason::AtCapacity { .. } => "AtCapacity",
        Reason::Refused { .. } => "Refused",
        Reason::UsedUp { .. } => "UsedUp",
        Reason::Held { .. } => "Held",
        _ => "Other",
    }
}

fn window_of(bucket: &Bucket) -> Window {
    let resets_at = match &bucket.refill {
        Refill::FixedWindow { resets_at, .. } => *resets_at,
        _ => None,
    };
    Window {
        bucket: bucket.id.clone(),
        label: bucket.label.clone(),
        left_permille: UsageReport::fraction_permille(bucket)
            .map(|used| 1000_u16.saturating_sub(used)),
        status: serde_json::to_value(&bucket.status)
            .ok()
            .and_then(|value| value.as_str().map(str::to_owned))
            .unwrap_or_else(|| "unknown".to_owned()),
        resets_at,
    }
}

pub(crate) fn reading_of(last: Option<Last>) -> Reading {
    let Some(last) = last else {
        return Reading::default();
    };
    let unsupported_because = match &last.report {
        Some(report) if !report.supported => Some(
            report
                .unsupported_because
                .clone()
                .unwrap_or_else(|| "it reports no usage".to_owned()),
        ),
        _ => None,
    };
    Reading {
        read_at: last.report.as_ref().map(|_| last.read_at.seconds()),
        age_seconds: last.report.as_ref().map(|_| last.age().as_secs()),
        fresh: last.fresh(),
        failed: last.why.clone(),
        unsupported_because,
        through_canoa: None,
        windows: last
            .report
            .iter()
            .flat_map(|report| report.buckets.iter().map(window_of))
            .collect(),
    }
}

/// What the home's last reading of `login` said, as `canoa roles` shows it; nothing is read anew.
pub(crate) fn kept_reading(book: &SeatBook, login: &str) -> Reading {
    reading_of(book.reading(login))
}

/// A reading in a few words: the least left of its windows and how old it is, or why it is not known.
pub(crate) fn left_text(usage: &Reading) -> String {
    if let Some(spent) = usage.through_canoa {
        return spent.text();
    }
    let left = usage
        .windows
        .iter()
        .filter_map(|window| window.left_permille)
        .min()
        .map_or_else(
            || "left unknown".to_owned(),
            |left| format!("{}.{}% left", left / 10, left % 10),
        );
    let age = usage
        .age_seconds
        .map_or_else(|| "never read".to_owned(), age_text);
    match &usage.failed {
        Some(why) => format!("{left}, {age}; the newest reading failed: {why}"),
        None => match &usage.unsupported_because {
            Some(why) => format!("{left} ({age}). {why}"),
            None => format!("{left} ({age})"),
        },
    }
}

fn age_text(seconds: u64) -> String {
    if seconds < 60 {
        format!("read {seconds} s ago")
    } else {
        format!("read {} min ago", seconds / 60)
    }
}

/// How long `canoa roles` waits for the logins to say what they have left.
const READ_WITHIN: Duration = Duration::from_secs(10);

/// The roles of `config` (or the one named `only`) as canoa.cfg writes them: each with its members and the login each counts
/// on, shown while their usage is read.
pub(crate) fn outline(config: &Config, only: Option<&str>) -> Vec<String> {
    let mut lines = Vec::new();
    for (name, role) in &config.roles {
        if only.is_some_and(|only| only != name.as_str()) {
            continue;
        }
        lines.push(fit(&format!(
            "{name} ({}): reading each login's usage, {} s at most",
            role.strategies,
            READ_WITHIN.as_secs()
        )));
        for member in &role.members {
            let login = super::seats::login_of(config, &member.agent, member.account.as_deref())
                .unwrap_or_else(|| super::seats::agent_login(&member.agent));
            lines.push(fit(&format!("  {}  {}", member.id(), shown_login(&login))));
        }
    }
    lines
}

/// The roles of `config` (or the one named `only`) as they stand, with the seats and readings of `book` when the home's runs'
/// database opened.
///
/// # Errors
///
/// No role of that name, or the account store could not be opened.
pub(crate) fn roles(
    config: &Config,
    home: &Path,
    book: Option<&Arc<SeatBook>>,
    only: Option<&str>,
) -> Result<Vec<RoleRow>, String> {
    if let Some(name) = only
        && !config.roles.contains_key(name)
    {
        return Err(format!("no role called {name}"));
    }
    let store = crate::accounts::Accounts::open(config, home).map_err(|error| error.to_string())?;
    let endpoints = Endpoints::default();
    let listed: Vec<_> = config
        .roles
        .iter()
        .filter(|(name, _)| only.is_none_or(|only| only == name.as_str()))
        .map(|(name, role)| {
            let gather = Gather::new(config, &store, &endpoints, role);
            (name, role, roles::pool_of(config, name, role), gather)
        })
        .collect();
    // Every member of every role listed is read before any row is made, those of different logins at the same time.
    let wanted: Vec<_> = listed
        .iter()
        .flat_map(|(.., pool, gather)| pool.members.iter().map(move |member| (gather, member)))
        .collect();
    let read = || roles::read_within(&wanted, crate::usage_splice::unix_now(), READ_WITHIN);
    match book {
        Some(book) => super::readings::through(book, read),
        None => read(),
    }
    let mut rows: Vec<RoleRow> = listed
        .iter()
        .map(|(name, role, pool, gather)| role_row(config, book, (name, role), (pool, gather)))
        .collect();
    drop(listed);
    let catalogs = crate::accounts::matching::Catalogs::new(config);
    let now = crate::usage_splice::unix_now();
    let recent = std::cell::OnceCell::new();
    for member in rows.iter_mut().flat_map(|row| &mut row.members) {
        let account = account_of(config, &member.agent, member.account.as_deref());
        if member.usage.windows.is_empty()
            && let Some((_, account)) = account
            && catalogs.kind(&account).is_some_and(|kind| kind.key)
        {
            member.usage.through_canoa = Some(
                recent
                    .get_or_init(|| super::spending::Recent::read(home, now))
                    .account(&account.usage_id()),
            );
        }
    }
    name_models(config, &store, book, &mut rows);
    Ok(rows)
}

/// The account a member of `agent` runs on: the one it names, or the login of its harness.
fn account_of(
    config: &Config,
    agent: &str,
    account: Option<&str>,
) -> Option<(String, AccountConfig)> {
    let entry = config.entries.iter().find(|entry| entry.name == agent)?;
    let EntryKind::Harness {
        harness, accounts, ..
    } = &entry.kind
    else {
        return None;
    };
    if let Some(name) = account.or_else(|| accounts.first().map(String::as_str))
        && name != coqui_acp_api::LOCAL_ACCOUNT
    {
        return Some((name.to_owned(), config.accounts.get(name)?.clone()));
    }
    Some((
        coqui_acp_api::LOCAL_ACCOUNT.to_owned(),
        AccountConfig::local(harness),
    ))
}

/// Gives each member whose usage was read the model families its account offers, each account listed once.
fn name_models(
    config: &Config,
    store: &Arc<crate::accounts::Accounts>,
    book: Option<&Arc<SeatBook>>,
    rows: &mut [RoleRow],
) {
    let mut wanted: Vec<(String, AccountConfig)> = Vec::new();
    let mut places = Vec::new();
    for (role, row) in rows.iter().enumerate() {
        for (at, member) in row.members.iter().enumerate() {
            if member.usage.read_at.is_none() {
                continue;
            }
            let Some(named) = account_of(config, &member.agent, member.account.as_deref()) else {
                continue;
            };
            let listed = wanted.iter().position(|each| *each == named);
            let listed = listed.unwrap_or_else(|| {
                wanted.push(named);
                wanted.len() - 1
            });
            places.push((role, at, listed));
        }
    }
    let listed = crate::options::account_listings(config, store, &wanted);
    for (role, at, account) in places {
        let member = &mut rows[role].members[at];
        let login = super::seats::login_of(config, &member.agent, member.account.as_deref())
            .unwrap_or_else(|| super::seats::agent_login(&member.agent));
        let report = book
            .and_then(|book| book.reading(&login))
            .filter(|last| last.why.is_none())
            .and_then(|last| last.report);
        let now = crate::usage_splice::unix_now();
        member.models = Some(Typed(crate::model_families::of(
            &listed[account],
            report.as_ref(),
            now,
        )));
    }
}

fn role_row(
    config: &Config,
    book: Option<&Arc<SeatBook>>,
    (name, role): (&str, &RoleConfig),
    (pool, gather): (&Pool<RoleMember>, &Gather<'_>),
) -> RoleRow {
    let starter = Mover::new(&Idle, "", &[]);
    let logins: Vec<String> = role
        .members
        .iter()
        .map(|member| {
            super::seats::login_of(config, &member.agent, member.account.as_deref())
                .unwrap_or_else(|| super::seats::agent_login(&member.agent))
        })
        .collect();
    let room = book
        .and_then(|book| book.counts(&logins).ok())
        .map(|room| room.with_member_ids(role.members.iter().map(|member| member.id())));
    let ask = Ask::new(crate::usage_splice::unix_now()).stick(role.stick);
    let decide = || {
        let board = Switchboard::new(pool, &*MEMORY, gather, &starter)
            .usage(gather)
            .holds(gather);
        match &room {
            Some(room) => board.occupancy(room).resolve(&ask),
            None => board.resolve(&ask),
        }
    };
    let decided = match book {
        Some(book) => super::readings::through(book, decide),
        None => decide(),
    };
    let (serving, skipped, soonest) = match &decided {
        Ok(chosen) => (Some(chosen.member.clone()), chosen.skipped.clone(), None),
        Err(NoneLeft {
            reasons, soonest, ..
        }) => (None, reasons.clone(), *soonest),
    };
    let now = crate::usage_splice::unix_now();
    let members = role
        .members
        .iter()
        .zip(&logins)
        .enumerate()
        .map(|(at, (member, login))| {
            let id = member.id();
            let refusal =
                book.and_then(|book| book.last_refusal(login, member.model.as_deref(), now));
            let why_not = skipped.iter().find(|each| each.member == id).map(|each| {
                let text = match (&each.reason, &refusal) {
                    (Reason::Refused { .. }, Some(refusal)) if refusal.is_credit() => {
                        credit_text(refusal.said.as_deref())
                    }
                    _ => each.reason.text(),
                };
                WhyNot {
                    kind: kind_of(&each.reason),
                    text,
                    until: each.reason.until(),
                }
            });
            MemberRow {
                serving: serving.as_deref() == Some(id.as_str()),
                id,
                agent: member.agent.clone(),
                account: member.account.clone(),
                model: member.model.clone(),
                priority: member.priority,
                max_concurrent: member.max_concurrent,
                login: shown_login(login).into_owned(),
                runs: room
                    .as_ref()
                    .and_then(|room| room.accounts.get(at))
                    .map(|each| each.active),
                why_not,
                refused_at: refusal.as_ref().map(|refusal| refusal.at),
                refused_kind: refusal.as_ref().and_then(|refusal| refusal.kind.clone()),
                refused_said: refusal.as_ref().and_then(|refusal| refusal.said.clone()),
                usage: reading_of(book.and_then(|book| book.reading(login))),
                models: None,
            }
        })
        .collect();
    RoleRow {
        name: name.to_owned(),
        strategy: role.strategies.to_string(),
        serving,
        soonest,
        members,
    }
}

/// The pools of `config` (or the one named `only`) as they stand: each account's login, runs and last reading, read again when
/// older than two minutes.
///
/// # Errors
///
/// No pool of that name, or the account store could not be opened.
pub(crate) fn pools(
    config: &Config,
    home: &Path,
    book: Option<&Arc<SeatBook>>,
    only: Option<&str>,
) -> Result<Vec<PoolRow>, String> {
    if let Some(name) = only
        && !config.pools.contains_key(name)
    {
        return Err(format!("no pool called {name}"));
    }
    let store = crate::accounts::Accounts::open(config, home).map_err(|error| error.to_string())?;
    let listed: Vec<_> = config
        .pools
        .iter()
        .filter(|(name, _)| only.is_none_or(|only| only == name.as_str()))
        .collect();
    if let Some(book) = book {
        // One account of each login, so that each is asked once.
        let logins: BTreeMap<String, (&String, &crate::config::AccountConfig)> = listed
            .iter()
            .flat_map(|(_, pool)| &pool.accounts)
            .filter_map(|account| {
                let held = config.accounts.get(account)?;
                Some((super::seats::account_login(account, held), (account, held)))
            })
            .collect();
        std::thread::scope(|scope| {
            for (account, held) in logins.into_values() {
                let store = &store;
                scope.spawn(move || {
                    crate::pools::gather::read_through(
                        book,
                        config,
                        (account, held),
                        store,
                        &Endpoints::default(),
                    )
                });
            }
        });
    }
    let mut rows = Vec::new();
    for (name, pool) in listed {
        let accounts: Vec<(&String, Option<&crate::config::AccountConfig>, String)> = pool
            .accounts
            .iter()
            .map(|account| {
                let config_of = config.accounts.get(account);
                let login = config_of.map_or_else(
                    || account.clone(),
                    |held| super::seats::account_login(account, held),
                );
                (account, config_of, login)
            })
            .collect();
        let logins: Vec<String> = accounts.iter().map(|(_, _, login)| login.clone()).collect();
        let room = book.and_then(|book| book.counts(&logins).ok());
        let accounts = accounts
            .into_iter()
            .enumerate()
            .map(|(at, (account, held, login))| {
                let usage = match (book, held) {
                    (Some(book), Some(_)) => reading_of(book.reading(&login)),
                    _ => Reading::default(),
                };
                AccountRow {
                    name: account.clone(),
                    runs: room
                        .as_ref()
                        .and_then(|room| room.accounts.get(at))
                        .map(|each| each.active),
                    login: shown_login(&login).into_owned(),
                    usage,
                }
            })
            .collect();
        rows.push(PoolRow {
            name: name.clone(),
            standard: pool.standard.clone(),
            strategy: pool.strategies.to_string(),
            accounts,
        });
    }
    Ok(rows)
}

/// The width a listing's lines are kept to.
const WIDTH: usize = 100;

/// `text` cut to [`WIDTH`] characters.
fn fit(text: &str) -> String {
    if text.chars().count() <= WIDTH {
        return text.to_owned();
    }
    let mut cut: String = text.chars().take(WIDTH - 1).collect();
    cut.push('…');
    cut
}

fn when(seconds: i64) -> String {
    crate::utc::rfc3339_unix(seconds)
}

/// The lines of a reading, under a member or an account.
fn reading_lines(usage: &Reading) -> Vec<String> {
    if let Some(spent) = usage.through_canoa {
        return vec![format!("      {}", spent.text())];
    }
    let mut lines = Vec::new();
    let read = match (usage.read_at, usage.age_seconds) {
        (Some(at), Some(age)) => format!("{} ({})", age_text(age), when(at)),
        _ => "never read".to_owned(),
    };
    if usage.windows.is_empty() {
        lines.push(fit(&format!("      usage: no window reported, {read}")));
    }
    for window in &usage.windows {
        let name = window.label.as_deref().unwrap_or(&window.bucket);
        let left = window.left_permille.map_or_else(
            || window.status.clone(),
            |left| format!("{}.{}% left", left / 10, left % 10),
        );
        let resets = window
            .resets_at
            .map_or_else(String::new, |at| format!(", refills {}", when(at)));
        lines.push(fit(&format!("      {name}: {left}, {read}{resets}")));
    }
    if let Some(why) = &usage.failed {
        lines.push(format!("      the newest reading failed: {why}"));
    } else if let Some(why) = &usage.unsupported_because {
        lines.push(fit(&format!("      {why}")));
    }
    lines
}

fn runs_text(runs: Option<u32>, max: Option<u32>) -> String {
    match (runs, max) {
        (Some(runs), Some(max)) => format!("{runs} of {max} runs"),
        (Some(runs), None) => format!("{runs} runs"),
        (None, _) => "runs not counted".to_owned(),
    }
}

fn credit_text(said: Option<&str>) -> String {
    match said {
        Some(said) if !said.is_empty() => format!("no credit left: {said}"),
        _ => "no credit left".to_owned(),
    }
}

/// The text `canoa roles` prints.
pub(crate) fn roles_text(rows: &[RoleRow]) -> Vec<String> {
    let mut lines = Vec::new();
    for role in rows {
        let unread = role.members.iter().any(|member| {
            member
                .why_not
                .as_ref()
                .is_some_and(|why| why.text == roles::NOT_READ)
        });
        let serving = role.serving.as_deref().map_or_else(
            || {
                let soonest = role.soonest.map_or_else(String::new, |at| {
                    format!("; the soonest refills {}", when(at))
                });
                let read = if unread { " that was read" } else { "" };
                format!("no member{read} has room{soonest}")
            },
            |member| format!("serving {member}"),
        );
        lines.push(fit(&format!(
            "{} ({}): {serving}",
            role.name, role.strategy
        )));
        for member in &role.members {
            let credit = member.refused_kind.as_deref() == Some(super::readings::CREDIT_KIND);
            let state = match (&member.why_not, member.serving, member.refused_at) {
                (_, true, Some(at)) if credit => {
                    format!(
                        "serving; no credit left {}, no word of room since",
                        when(at)
                    )
                }
                (_, true, Some(at)) => {
                    format!("serving; refused {}, no word of room since", when(at))
                }
                (_, true, None) => "serving".to_owned(),
                (Some(why), ..) => why.text.clone(),
                (None, false, Some(at)) if credit => {
                    format!(
                        "to be tried; no credit left {}, no word of room since",
                        when(at)
                    )
                }
                (None, false, Some(at)) => {
                    format!("to be tried; refused {}, no word of room since", when(at))
                }
                (None, false, None) => "has room".to_owned(),
            };
            let named = format!(
                "  {}  {}  {}",
                member.id,
                member.login,
                runs_text(member.runs, member.max_concurrent)
            );
            // Why a member is out is never what a long login cuts off.
            let line = format!("{named}  {state}");
            if line.chars().count() <= WIDTH {
                lines.push(line);
            } else {
                lines.push(fit(&named));
                lines.push(fit(&format!("      {state}")));
            }
            if member.why_not.is_none()
                && credit
                && let Some(said) = &member.refused_said
            {
                lines.push(fit(&format!("      it said: {said}")));
            }
            lines.extend(reading_lines(&member.usage));
            if let Some(models) = &member.models {
                lines.extend(wrapped(&crate::model_families::text(&models.0)));
            }
        }
    }
    lines
}

/// `text` under a member, broken at its commas to the listing's width.
fn wrapped(text: &str) -> Vec<String> {
    let mut lines = Vec::new();
    let mut line = String::new();
    for part in text.split(", ") {
        if line.is_empty() {
            line = format!("      {part}");
        } else if line.chars().count() + part.chars().count() + 2 < WIDTH {
            line.push_str(", ");
            line.push_str(part);
        } else {
            lines.push(fit(&format!("{line},")));
            line = format!("        {part}");
        }
    }
    lines.push(fit(&line));
    lines
}

/// The text `canoa pools` prints.
pub(crate) fn pools_text(rows: &[PoolRow]) -> Vec<String> {
    let mut lines = Vec::new();
    for pool in rows {
        lines.push(fit(&format!(
            "{} ({}, {})",
            pool.name, pool.standard, pool.strategy
        )));
        for account in &pool.accounts {
            lines.push(fit(&format!(
                "  {}  {}  {}",
                account.name,
                account.login,
                runs_text(account.runs, None)
            )));
            lines.extend(reading_lines(&account.usage));
        }
    }
    lines
}

/// What the runs spent, summed by `key` of each.
#[derive(Serialize, Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Spent {
    pub(crate) key: String,
    /// The runs counted.
    pub(crate) runs: u32,
    /// Those whose agent said what they spent.
    pub(crate) priced: u32,
    /// What those spent, in millionths of a dollar.
    pub(crate) micro_usd: i64,
    /// Reported tokens of turns without a price.
    pub(crate) unpriced_tokens: u64,
    /// Runs that reported neither a price nor a token count.
    pub(crate) unreported: u32,
}

/// What `rows` spent, by `key` of each, of those in `project` (when named) created at or after `since` (Unix milliseconds).
pub(crate) fn spent(
    rows: &[super::records::Run],
    key: impl Fn(&super::records::Run) -> Option<String>,
    (project, since): (Option<&str>, Option<i64>),
) -> Vec<Spent> {
    let mut sums: BTreeMap<String, Spent> = BTreeMap::new();
    for row in rows {
        if project.is_some_and(|project| row.project.as_deref() != Some(project))
            || since.is_some_and(|since| row.created < since)
        {
            continue;
        }
        let name = key(row).unwrap_or_else(|| "(none)".to_owned());
        let sum = sums.entry(name.clone()).or_insert_with(|| Spent {
            key: name,
            ..Spent::default()
        });
        sum.runs += 1;
        let tokens = super::spending::unpriced_tokens(row);
        if let Some(spend) = row.spend {
            sum.priced += 1;
            sum.micro_usd = sum.micro_usd.saturating_add(spend);
        } else if tokens.is_none() {
            sum.unreported += 1;
        }
        sum.unpriced_tokens = sum.unpriced_tokens.saturating_add(tokens.unwrap_or(0));
    }
    sums.into_values().collect()
}

/// The text of [`spent`]'s sums.
pub(crate) fn spent_text(sums: &[Spent]) -> Vec<String> {
    sums.iter()
        .map(|sum| {
            let mut figures = Vec::new();
            if sum.priced > 0 {
                figures.push(super::spending::dollars(
                    u64::try_from(sum.micro_usd).unwrap_or(0),
                ));
            }
            if sum.unpriced_tokens > 0 {
                figures.push(format!("{} tokens", sum.unpriced_tokens));
            }
            if sum.unreported > 0 {
                figures.push(format!(
                    "{} said nothing of what they spent",
                    sum.unreported
                ));
            }
            format!("{}  {} runs  {}", sum.key, sum.runs, figures.join(", "))
        })
        .collect()
}
