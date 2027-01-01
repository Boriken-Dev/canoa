//! Spend reported by the turns Canoa ran, using the host's usage log and the standalone runners' task records.

#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "paths are std's"
)]

use std::{collections::BTreeMap, path::Path};

use coqui_acp_api::Spend;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use super::records::{FILE, Run, Runs};

const DAY: i64 = 86_400;
pub(crate) const TURNS: &str = "turnUsage";

/// One prompt reply's figures, kept with the task in the run row.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub(crate) struct Turn {
    at: i64,
    account: Option<String>,
    tokens: u64,
    cost_micro_usd: Option<u64>,
}

impl Turn {
    pub(crate) fn new(account: Option<String>, spent: &Spend) -> Self {
        Self {
            at: crate::usage_splice::unix_now(),
            account,
            tokens: token_count([
                spent.input,
                spent.output,
                spent.cache_read,
                spent.cache_write,
            ]),
            cost_micro_usd: spent.cost_micro_usd,
        }
    }
}

pub(crate) fn token_count(counts: [u64; 4]) -> u64 {
    counts.into_iter().fold(0, u64::saturating_add)
}

fn turns(metadata: Option<&Map<String, Value>>) -> Vec<Turn> {
    metadata
        .and_then(|metadata| metadata.get(TURNS))
        .and_then(|turns| Vec::deserialize(turns).ok())
        .unwrap_or_default()
}

/// Persists the account's stable id, which survives a rename. Figure totals remain available for runs on other logins.
pub(crate) fn record_run(
    metadata: Option<&mut Map<String, Value>>,
    config: &crate::config::Config,
) -> Option<i64> {
    let metadata = metadata?;
    let mut turns = turns(Some(metadata));
    if turns.is_empty() {
        return None;
    }
    for turn in &mut turns {
        turn.account = turn.account.as_ref().and_then(|name| {
            config
                .accounts
                .get(name)
                .map(crate::config::AccountConfig::usage_id)
        });
    }
    let cost = sum(&turns).cost_micro_usd;
    if let Ok(value) = serde_json::to_value(turns) {
        metadata.insert(TURNS.to_owned(), value);
    }
    cost.map(|cost| i64::try_from(cost).unwrap_or(i64::MAX))
}

fn run_turns(row: &Run) -> Vec<Turn> {
    let task = row
        .task
        .as_deref()
        .and_then(|task| serde_json::from_str::<coqui_a2a::model::Task>(task).ok());
    turns(task.as_ref().and_then(|task| task.metadata.as_ref()))
}

pub(crate) fn unpriced_tokens(row: &Run) -> Option<u64> {
    sum(&run_turns(row)).unpriced_tokens
}

fn sum(turns: &[Turn]) -> Period {
    let mut period = Period::default();
    for turn in turns {
        period.add(turn.tokens, turn.cost_micro_usd);
    }
    period
}

/// USD where reported and tokens from the remaining reports.
#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
pub(crate) struct Period {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) cost_micro_usd: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) unpriced_tokens: Option<u64>,
}

impl Period {
    fn add(&mut self, tokens: u64, cost: Option<u64>) {
        if let Some(cost) = cost {
            let total = self.cost_micro_usd.get_or_insert(0);
            *total = total.saturating_add(cost);
        } else if tokens > 0 {
            let total = self.unpriced_tokens.get_or_insert(0);
            *total = total.saturating_add(tokens);
        }
    }

    fn words(self) -> String {
        match (self.cost_micro_usd, self.unpriced_tokens) {
            (Some(cost), Some(tokens)) => format!("{} and {tokens} tokens", dollars(cost)),
            (Some(cost), None) => dollars(cost),
            (None, Some(tokens)) => format!("{tokens} tokens"),
            (None, None) => "no recorded usage".to_owned(),
        }
    }
}

pub(crate) fn dollars(cost: u64) -> String {
    format!("${}.{:06}", cost / 1_000_000, cost % 1_000_000)
}

/// Today's UTC window and the trailing 30 days for this Canoa home.
#[derive(Clone, Copy, Debug, Default, Serialize, PartialEq, Eq)]
pub(crate) struct ThroughCanoa {
    today_utc: Period,
    last_30_days: Period,
}

impl ThroughCanoa {
    pub(crate) fn text(self) -> String {
        format!(
            "through Canoa: {} today (UTC), {} in the last 30 days",
            self.today_utc.words(),
            self.last_30_days.words()
        )
    }
}

pub(crate) struct Recent(BTreeMap<String, ThroughCanoa>);

impl Recent {
    pub(crate) fn read(home: &Path, now: i64) -> Self {
        let mut accounts = BTreeMap::<String, ThroughCanoa>::new();
        let today = now - now.rem_euclid(DAY);
        let from = now - 30 * DAY;
        let mut add = |id: &str, at: i64, tokens, cost| {
            if (from..=now).contains(&at) {
                let totals = accounts.entry(id.to_owned()).or_default();
                totals.last_30_days.add(tokens, cost);
                if at >= today {
                    totals.today_utc.add(tokens, cost);
                }
            }
        };
        crate::usage_log::each_spending(home, from, &mut add);
        let dir = super::dir(home);
        if dir.join(FILE).is_file()
            && let Ok(runs) = Runs::open(&dir)
        {
            match runs.since_activity(from.saturating_mul(1000)) {
                Ok(rows) => {
                    for row in &rows {
                        for turn in run_turns(row) {
                            if let Some(id) = turn.account.as_deref() {
                                add(id, turn.at, turn.tokens, turn.cost_micro_usd);
                            }
                        }
                    }
                }
                Err(error) => tracing::warn!("the runs' usage could not be read: {error}"),
            }
        }
        Self(accounts)
    }

    pub(crate) fn account(&self, id: &str) -> ThroughCanoa {
        self.0.get(id).copied().unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn key_spend_combines_host_and_run_turns_in_each_window_by_account_id() {
        let home = crate::test_isolation::temp_dir()
            .join(format!("canoa-key-spending-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        let now = 21_000 * DAY + 1;
        let log = crate::usage_log::UsageLog::open(crate::usage_log::dir_of(&home), 400, now);
        let mut spend = Spend::new("s1");
        spend.cost_micro_usd = Some(125_000);
        log.record(
            &crate::usage_log::Turn {
                account: "id-key",
                harness: "claude",
                session: "s1",
                parent: None,
                model: None,
                profile: None,
                role: None,
            },
            &spend,
            now,
        );
        let dir = crate::run::dir(&home);
        let runs = Runs::open(&dir).expect("runs");
        let task = json!({"id": "r", "contextId": "r", "status": {"state": "completed"}, "metadata": {
            (TURNS): [
                {"at": now, "account": "id-key", "tokens": 12, "cost_micro_usd": null},
                {"at": now - DAY, "account": "id-key", "tokens": 6, "cost_micro_usd": null},
                {"at": now - 31 * DAY, "account": "id-key", "tokens": 90, "cost_micro_usd": null},
                {"at": now, "account": "id-other", "tokens": 100, "cost_micro_usd": null}
            ]
        }});
        runs.put_new(&Run {
            id: "r".to_owned(),
            ended: Some(now * 1000),
            task: Some(task.to_string()),
            ..Run::default()
        })
        .expect("run written");
        let recent = Recent::read(&home, now);
        let usage = recent.account("id-key");
        assert_eq!(
            usage.today_utc,
            Period {
                cost_micro_usd: Some(125_000),
                unpriced_tokens: Some(12)
            }
        );
        assert_eq!(
            usage.last_30_days,
            Period {
                cost_micro_usd: Some(125_000),
                unpriced_tokens: Some(18)
            }
        );
        assert_eq!(
            recent.account("id-other").today_utc.unpriced_tokens,
            Some(100)
        );
        assert!(usage.text().contains("through Canoa"));
        drop(runs);
        drop(log);
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn spent_counts_claude_cost_codex_tokens_and_an_old_unreported_run() {
        let task = json!({"id": "codex", "contextId": "codex", "status": {"state": "completed"}, "metadata": {
            (TURNS): [{"at": 0, "account": null, "tokens": 35, "cost_micro_usd": null}]
        }});
        let rows = [
            Run {
                spend: Some(5_500),
                ..Run::default()
            },
            Run {
                task: Some(task.to_string()),
                ..Run::default()
            },
            Run::default(),
        ];
        let totals = crate::run::standing::spent(&rows, |_| None, (None, None));
        assert_eq!(totals[0].priced, 1);
        assert_eq!(totals[0].micro_usd, 5_500);
        assert_eq!(totals[0].unpriced_tokens, 35);
        assert_eq!(totals[0].unreported, 1);
    }
}
