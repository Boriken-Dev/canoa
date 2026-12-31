//! The model families an account offers, from its own model list, with what its usage report says of each: what the usage
//! page, `canoa accounts list` and `canoa roles` show. Nothing here asks a provider; the list and the report are given.

use coqui_acp_api::guatiao::{FromValue, Schema, ToValue};
use coqui_acp_api::{Bucket, Coverage, ModelInfo, Refill, Source, Status, UsageReport};

use crate::options::LookedUp;

/// One family of models and what is left of it.
#[derive(ToValue, FromValue, Schema, Clone, Debug, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao)]
pub(crate) struct ModelFamily {
    /// The family, or the releases of it that limits of their own set apart, joined by ` / `.
    pub(crate) name: String,
    /// The provider reports limits and none of them covers the family.
    pub(crate) unlimited: bool,
    /// The least left among the allowances that cover it, in thousandths; absent when unlimited, or when nothing says.
    pub(crate) left_permille: Option<u16>,
}

/// What an account's model list says, by family.
#[derive(ToValue, FromValue, Schema, Clone, Debug, Default, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao)]
pub(crate) struct AccountModels {
    pub(crate) families: Vec<ModelFamily>,
    /// Why there is no list at all; `families` is empty then.
    pub(crate) unknown_because: Option<String>,
    /// Why the newest reading of the list failed, when `families` come from an earlier one.
    pub(crate) stale_because: Option<String>,
    /// How old that earlier list is, in seconds.
    pub(crate) age_seconds: Option<u64>,
    /// Set when the list was not asked for because of who holds the login: `in_use` or `until_chat`.
    pub(crate) not_read: Option<String>,
}

/// A model id without the provider's path, the tag, the date and the effort its vendor writes into it.
fn bare(id: &str, vendor: Option<&str>) -> String {
    let base = id.rsplit('/').next().unwrap_or(id);
    let base = base
        .split([':', '[', '@'])
        .next()
        .unwrap_or(base)
        .to_lowercase();
    let dated = |date: &str| date.len() == 8 && date.bytes().all(|byte| byte.is_ascii_digit());
    let base = match base.rsplit_once('-') {
        Some((model, date)) if dated(date) => model.to_owned(),
        _ => base,
    };
    crate::vendors::model_effort(vendor, &base).map_or(base, |(model, _)| model)
}

/// The release a listed model is of. An alias is read by the model it resolves to; `default` with none names none.
fn release_of(model: &ModelInfo, vendor: Option<&str>) -> Option<String> {
    let named = match model.resolved.as_deref() {
        Some(resolved) if !resolved.trim().is_empty() => resolved,
        _ if model.id == "default" => return None,
        _ => &model.id,
    };
    Some(bare(named, vendor)).filter(|release| !release.trim().is_empty())
}

/// The family of a release: its name without the version (`claude-opus-4-1` and `claude-opus-5` are both `claude-opus`).
fn family_of(release: &str) -> String {
    let words: Vec<&str> = words(release).filter(|word| !is_version(word)).collect();
    if words.is_empty() {
        release.to_owned()
    } else {
        words.join("-")
    }
}

fn words(name: &str) -> impl Iterator<Item = &str> {
    name.split(['-', '_', ' ']).filter(|word| !word.is_empty())
}

/// Whether a word of a model's name says which release it is rather than which model.
fn is_version(word: &str) -> bool {
    let digits = |text: &str| {
        !text.is_empty()
            && text
                .chars()
                .all(|each| each.is_ascii_digit() || each == '.')
    };
    digits(word)
        || word.strip_prefix('v').is_some_and(digits)
        || matches!(word, "latest" | "preview")
}

/// Whether a bucket names `model`: by an id or alias of it, or, for a bare word or a display name (`opus`, `Fable 2`), by
/// those words of its name.
fn names(named: &str, model: &ModelInfo, vendor: Option<&str>) -> bool {
    let ids = [Some(model.id.as_str()), model.resolved.as_deref()];
    let named = named.to_lowercase();
    if ids
        .iter()
        .flatten()
        .any(|id| id.to_lowercase() == named || bare(id, vendor) == named)
    {
        return true;
    }
    if named.contains(['-', '/', '.', ':']) {
        return false;
    }
    let wanted: Vec<&str> = words(&named).collect();
    !wanted.is_empty()
        && ids.iter().flatten().any(|id| {
            let id = bare(id, vendor);
            let held: Vec<&str> = words(&id).collect();
            held.windows(wanted.len()).any(|at| at == wanted)
        })
}

/// Whether a bucket is an allowance the provider holds the account to, not a count this host keeps.
fn is_limit(bucket: &Bucket) -> bool {
    bucket.status != Status::Disabled
        && !matches!(&bucket.source, Source::Other(source) if source == "recorded")
}

fn covers(bucket: &Bucket, models: &[&ModelInfo], vendor: Option<&str>) -> bool {
    match &bucket.models {
        Coverage::Only { models: named } => models
            .iter()
            .any(|model| named.iter().any(|each| names(each, model, vendor))),
        // A coverage nobody said counts for every model, as it does when a turn is refused.
        _ => true,
    }
}

/// What is left of `bucket` in thousandths; `None` when it gives no figure or its window has ended.
fn left_of(bucket: &Bucket, now: i64) -> Option<u16> {
    if matches!(&bucket.refill, Refill::FixedWindow { resets_at: Some(at), .. } if *at <= now) {
        return None;
    }
    if bucket.status == Status::Exhausted {
        return Some(0);
    }
    UsageReport::fraction_permille(bucket).map(|used| 1000_u16.saturating_sub(used))
}

/// The entry of `held` under `name`, added at the end when there is none.
fn entry<K: PartialEq, V: Default>(held: &mut Vec<(K, V)>, name: K) -> &mut V {
    let at = match held.iter().position(|(each, _)| *each == name) {
        Some(at) => at,
        None => {
            held.push((name, V::default()));
            held.len() - 1
        }
    };
    &mut held[at].1
}

/// The families of `models`, in the order the list first names each, with what `report` says of them. Releases of one
/// family that different limits cover are listed apart. `vendor` is the agent the list was read for.
pub(crate) fn families(
    models: &[ModelInfo],
    report: Option<&UsageReport>,
    now: i64,
    vendor: Option<&str>,
) -> Vec<ModelFamily> {
    type Releases<'a> = Vec<(String, Vec<&'a ModelInfo>)>;
    let mut grouped: Vec<(String, Releases<'_>)> = Vec::new();
    for model in models {
        let Some(release) = release_of(model, vendor) else {
            continue;
        };
        entry(entry(&mut grouped, family_of(&release)), release).push(model);
    }
    let limits: Vec<&Bucket> = report
        .filter(|report| report.supported)
        .map(|report| report.buckets.iter().filter(|b| is_limit(b)).collect())
        .unwrap_or_default();
    // A limit that names nothing listed may be on any of them, so no family is then said to have none.
    let all: Vec<&ModelInfo> = models.iter().collect();
    let unmatched = limits.iter().any(|bucket| !covers(bucket, &all, vendor));
    grouped
        .into_iter()
        .flat_map(|(family, releases)| {
            // The releases by which limits cover them.
            let mut alike: Vec<(Vec<usize>, Vec<String>)> = Vec::new();
            for (release, models) in releases {
                let covering = (0..limits.len())
                    .filter(|at| covers(limits[*at], &models, vendor))
                    .collect();
                entry(&mut alike, covering).push(release);
            }
            let apart = alike.len() > 1;
            let limits = &limits;
            alike
                .into_iter()
                .map(move |(covering, releases)| ModelFamily {
                    name: if apart {
                        releases.join(" / ")
                    } else {
                        family.clone()
                    },
                    unlimited: !limits.is_empty() && covering.is_empty() && !unmatched,
                    left_permille: covering
                        .iter()
                        .filter_map(|at| left_of(limits[*at], now))
                        .min(),
                })
        })
        .collect()
}

/// What a lookup of an account's list and its usage report come to.
pub(crate) fn of(listed: &LookedUp, report: Option<&UsageReport>, now: i64) -> AccountModels {
    let not_read = listed.not_read.map(|why| why.code().to_owned());
    if !listed.listing.known {
        let why = listed.listing.unknown_because.clone();
        return AccountModels {
            unknown_because: Some(why.unwrap_or_else(|| "its provider gave no list".to_owned())),
            not_read,
            ..AccountModels::default()
        };
    }
    AccountModels {
        families: families(&listed.listing.models, report, now, listed.vendor),
        unknown_because: None,
        stale_because: listed.stale_because.clone(),
        age_seconds: listed.age_seconds,
        not_read,
    }
}

/// How a listing's line says `models`: each family, with what is left of it where that is known, or why there is no list.
pub(crate) fn text(models: &AccountModels) -> String {
    if let Some(why) = &models.unknown_because {
        // A login in use, or one only a chat reads, is no fault of the list.
        return match models.not_read {
            Some(_) => format!("models: {why}"),
            None => format!("models unknown: {why}"),
        };
    }
    let listed = models
        .families
        .iter()
        .map(|family| match family.left_permille {
            Some(left) => format!("{} {}.{}% left", family.name, left / 10, left % 10),
            None if family.unlimited => format!("{} unlimited", family.name),
            // With no figure for it, as for an API key, the family is only named.
            None => family.name.clone(),
        })
        .collect::<Vec<_>>()
        .join(", ");
    match (&models.stale_because, models.age_seconds) {
        (Some(why), age) => format!(
            "models {listed} (as listed {} min ago: {why})",
            age.unwrap_or_default() / 60
        ),
        _ => format!("models {listed}"),
    }
}

#[cfg(test)]
#[path = "model_families/tests.rs"]
mod tests;
