//! The model families an account offers, from its own model list, with what its usage report says of each: what the usage
//! page, `canoa accounts list` and `canoa roles` show. Nothing here asks a provider; the list and the report are given.

use coqui_acp_api::guatiao::{FromValue, Schema, ToValue};
use coqui_acp_api::{Bucket, Coverage, ModelInfo, Refill, Source, Status, UsageReport};

use crate::options::LookedUp;

/// One family of models and what is left of it.
#[derive(ToValue, FromValue, Schema, Clone, Debug, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao)]
pub(crate) struct ModelFamily {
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
}

/// The family a listed model belongs to: its name without the provider's path, the version, the date and the tag
/// (`us/claude-opus-4-1-20250805` and `claude-opus-5` are both `claude-opus`). An alias is read by the model it resolves to;
/// `default` with none names no family.
fn family_of(model: &ModelInfo) -> Option<String> {
    let named = match model.resolved.as_deref() {
        Some(resolved) if !resolved.trim().is_empty() => resolved,
        _ if model.id == "default" => return None,
        _ => &model.id,
    };
    let base = named.rsplit('/').next().unwrap_or(named);
    let base = base
        .split([':', '[', '@'])
        .next()
        .unwrap_or(base)
        .to_lowercase();
    let words: Vec<&str> = words(&base).filter(|word| !is_version(word)).collect();
    let family = if words.is_empty() {
        base
    } else {
        words.join("-")
    };
    (!family.trim().is_empty()).then_some(family)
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
fn names(named: &str, model: &ModelInfo) -> bool {
    let ids = [Some(model.id.as_str()), model.resolved.as_deref()];
    let named = named.to_lowercase();
    if ids.iter().flatten().any(|id| id.to_lowercase() == named) {
        return true;
    }
    if named.contains(['-', '/', '.', ':']) {
        return false;
    }
    let wanted: Vec<&str> = words(&named).collect();
    !wanted.is_empty()
        && ids.iter().flatten().any(|id| {
            let id = id.to_lowercase();
            let held: Vec<&str> = words(&id).collect();
            held.windows(wanted.len()).any(|at| at == wanted)
        })
}

/// Whether a bucket is an allowance the provider holds the account to, not a count this host keeps.
fn is_limit(bucket: &Bucket) -> bool {
    bucket.status != Status::Disabled
        && !matches!(&bucket.source, Source::Other(source) if source == "recorded")
}

fn covers(bucket: &Bucket, models: &[&ModelInfo]) -> bool {
    match &bucket.models {
        Coverage::Only { models: named } => models
            .iter()
            .any(|model| named.iter().any(|each| names(each, model))),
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

/// The families of `models`, in the order the list first names each, with what `report` says of them.
pub(crate) fn families(
    models: &[ModelInfo],
    report: Option<&UsageReport>,
    now: i64,
) -> Vec<ModelFamily> {
    let mut grouped: Vec<(String, Vec<&ModelInfo>)> = Vec::new();
    for model in models {
        let Some(family) = family_of(model) else {
            continue;
        };
        match grouped.iter_mut().find(|(name, _)| *name == family) {
            Some((_, held)) => held.push(model),
            None => grouped.push((family, vec![model])),
        }
    }
    let limits: Vec<&Bucket> = report
        .filter(|report| report.supported)
        .map(|report| report.buckets.iter().filter(|b| is_limit(b)).collect())
        .unwrap_or_default();
    grouped
        .into_iter()
        .map(|(name, models)| {
            let covering: Vec<&&Bucket> = limits.iter().filter(|b| covers(b, &models)).collect();
            ModelFamily {
                name,
                unlimited: !limits.is_empty() && covering.is_empty(),
                left_permille: covering.iter().filter_map(|b| left_of(b, now)).min(),
            }
        })
        .collect()
}

/// What a lookup of an account's list and its usage report come to.
pub(crate) fn of(listed: &LookedUp, report: Option<&UsageReport>, now: i64) -> AccountModels {
    if !listed.listing.known {
        let why = listed.listing.unknown_because.clone();
        return AccountModels {
            unknown_because: Some(why.unwrap_or_else(|| "its provider gave no list".to_owned())),
            ..AccountModels::default()
        };
    }
    AccountModels {
        families: families(&listed.listing.models, report, now),
        unknown_because: None,
        stale_because: listed.stale_because.clone(),
        age_seconds: listed.age_seconds,
    }
}

/// How a listing's line says `models`: each family with what is left of it, or why there is no list.
pub(crate) fn text(models: &AccountModels) -> String {
    if let Some(why) = &models.unknown_because {
        return format!("models unknown: {why}");
    }
    let listed = models
        .families
        .iter()
        .map(|family| {
            let left = match family.left_permille {
                Some(left) => format!("{}.{}% left", left / 10, left % 10),
                None if family.unlimited => "unlimited".to_owned(),
                None => "unknown".to_owned(),
            };
            format!("{} {left}", family.name)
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
