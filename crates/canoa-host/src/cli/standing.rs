//! `canoa roles` and `canoa pools`: how the roles and pools of canoa.cfg stand, and with `--spent` what the runs spent. They read
//! the home's runs and keep what a usage reading gave; they take no lock of the home and start nothing a reading does not need.

use clap::Args;

use super::args::{ConfigArgs, Format};
use super::commands::{layers_of, print};
use super::{Failed, Front, home_of};
use crate::config::Config;
use crate::run::seats::{SeatBook, shown_login};
use crate::run::{self as runs, records::Runs, standing};

/// How many runs `--spent` reads, newest first.
const SPENT_RUNS: usize = 100_000;

/// `canoa roles` and `canoa pools`.
#[derive(Debug, Args)]
pub(super) struct StandingArgs {
    /// One role or pool; every one without.
    pub(super) name: Option<String>,
    /// Print it as JSON.
    #[arg(long)]
    pub(super) json: bool,
    /// What the runs spent instead, summed by member (`roles`) or by login (`pools`), as far as their agents said.
    #[arg(long)]
    pub(super) spent: bool,
    /// With --spent, only the runs of this project.
    #[arg(long, requires = "spent")]
    pub(super) project: Option<String>,
    /// With --spent, only the runs started since this day (YYYY-MM-DD, UTC) or this long ago (`7d`, `12h`).
    #[arg(long, requires = "spent")]
    pub(super) since: Option<String>,
    /// canoa.cfg, as `serve` reads it.
    #[arg(long, env = canoa::brand::CONFIG)]
    pub(super) config: Option<String>,
}

/// The start of `--since`, in Unix milliseconds.
fn since_of(text: &str, now_ms: i64) -> Result<i64, Failed> {
    let wrong = || {
        Failed::usage(format!(
            "--since {text:?} is neither YYYY-MM-DD nor a number of days (7d) or hours (12h)"
        ))
    };
    if let Some(count) = text.strip_suffix('d').or_else(|| text.strip_suffix('h')) {
        let count: i64 = count.parse().map_err(|_| wrong())?;
        let unit: i64 = if text.ends_with('d') {
            86_400_000
        } else {
            3_600_000
        };
        return Ok(now_ms.saturating_sub(count.saturating_mul(unit)));
    }
    let mut parts = text.splitn(3, '-').map(str::parse::<i32>);
    let (Some(Ok(year)), Some(Ok(month)), Some(Ok(day))) =
        (parts.next(), parts.next(), parts.next())
    else {
        return Err(wrong());
    };
    let month = u8::try_from(month)
        .ok()
        .and_then(|month| time::Month::try_from(month).ok())
        .ok_or_else(wrong)?;
    let day = u8::try_from(day)
        .ok()
        .and_then(|day| time::Date::from_calendar_date(year, month, day).ok())
        .ok_or_else(wrong)?;
    let seconds = day.midnight().assume_utc().unix_timestamp();
    Ok(seconds.saturating_mul(1000))
}

fn config_of(config: Option<&str>, front: &dyn Front) -> Result<Config, Failed> {
    let args = ConfigArgs {
        config: config.map(str::to_owned),
        format: Format::Text,
    };
    let layers = layers_of(&args, front, true)?;
    let config = Config::load_layers(&layers).map_err(Failed::usage)?;
    crate::network::stand_alone(&config, &layers);
    Ok(config)
}

/// Which of the two lists.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Listing {
    Roles,
    Pools,
}

/// `canoa roles [NAME]` or `canoa pools [NAME]`.
pub(super) fn standing(
    listing: Listing,
    args: &StandingArgs,
    front: &dyn Front,
) -> Result<(), Failed> {
    let home = home_of(front)?;
    let runs_dir = runs::dir(home.dir());
    if args.spent {
        return spent(listing, args, &runs_dir, front);
    }
    // Reading the logins' usage may take seconds: what canoa.cfg says is shown first.
    if listing == Listing::Roles && !args.json {
        let config = config_of(args.config.as_deref(), front)?;
        for line in standing::outline(&config, args.name.as_deref()) {
            print(front, &line)?;
        }
        print(front, "")?;
    }
    let (lines, json, counted) =
        listed(listing, args.name.as_deref(), args.config.as_deref(), front)?;
    if args.json {
        return print(front, &json.to_string());
    }
    if !counted {
        print(
            front,
            "the runs' database could not be opened: no run is counted and no reading is shown",
        )?;
    }
    for line in lines {
        print(front, &line)?;
    }
    Ok(())
}

/// The roles or pools of canoa.cfg (`config`, as `--config` names it), or the one `name`, as they stand: the lines that show
/// them, their JSON, and whether the runs could be counted.
pub(super) fn listed(
    listing: Listing,
    name: Option<&str>,
    config: Option<&str>,
    front: &dyn Front,
) -> Result<(Vec<String>, serde_json::Value, bool), Failed> {
    let home = home_of(front)?;
    let runs_dir = runs::dir(home.dir());
    let config = config_of(config, front)?;
    let book = match SeatBook::open(&runs_dir, "list", None) {
        Ok(book) => Some(book),
        Err(error) => {
            tracing::warn!("the runs cannot be counted and no reading is kept: {error}");
            None
        }
    };
    let (lines, json) = match listing {
        Listing::Roles => {
            let rows =
                standing::roles(&config, home.dir(), book.as_ref(), name).map_err(Failed::usage)?;
            (
                standing::roles_text(&rows),
                serde_json::json!({ "roles": rows }),
            )
        }
        Listing::Pools => {
            let rows =
                standing::pools(&config, home.dir(), book.as_ref(), name).map_err(Failed::usage)?;
            (
                standing::pools_text(&rows),
                serde_json::json!({ "pools": rows }),
            )
        }
    };
    Ok((lines, json, book.is_some()))
}

fn spent(
    listing: Listing,
    args: &StandingArgs,
    runs_dir: &std::path::Path,
    front: &dyn Front,
) -> Result<(), Failed> {
    let now_ms = runs::runner::now_ms();
    let since = args
        .since
        .as_deref()
        .map(|text| since_of(text, now_ms))
        .transpose()?;
    let rows = Runs::open(runs_dir).map_err(Failed::run)?;
    let (listed, _) = rows.list(SPENT_RUNS).map_err(Failed::run)?;
    let name = args.name.clone();
    let sums = match listing {
        Listing::Roles => {
            let listed: Vec<_> = listed
                .into_iter()
                .filter(|row| {
                    row.role.is_some()
                        && name
                            .as_ref()
                            .is_none_or(|name| row.role.as_ref() == Some(name))
                })
                .collect();
            standing::spent(
                &listed,
                |row| row.member.clone(),
                (args.project.as_deref(), since),
            )
        }
        Listing::Pools => {
            let listed: Vec<_> = listed
                .into_iter()
                .filter(|row| {
                    name.as_ref().is_none_or(|name| {
                        row.login.as_deref().map(shown_login) == Some(shown_login(name))
                    })
                })
                .collect();
            standing::spent(
                &listed,
                |row| {
                    row.login
                        .as_deref()
                        .map(|login| shown_login(login).into_owned())
                },
                (args.project.as_deref(), since),
            )
        }
    };
    if args.json {
        return print(front, &serde_json::json!({ "spent": sums }).to_string());
    }
    for line in standing::spent_text(&sums) {
        print(front, &line)?;
    }
    Ok(())
}
