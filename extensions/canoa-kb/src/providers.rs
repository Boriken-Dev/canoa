//! The knowledge providers (`kb_provider`) beside the overlays' own index: which ones a connection may search, the fan-out of a
//! `kb_search` to them, the merge of their hits with the index's passages and the `kb_provider_read` tool.
//!
//! A provider is tied to overlays by name (`KbProviderInfo::overlays`) or global. A connection may search a provider when it is
//! global or covers an overlay the connection applies; a search that names one `overlay` reaches the global providers and the ones
//! that cover it. A provider that errors, takes longer than `[host.kb] provider_seconds` (default 15) or answers what a hit cannot be made of is left out of that
//! answer with a note; it never fails the search.

use alloc::sync::Arc;
use core::time::Duration;
use std::sync::mpsc;
use std::time::Instant;

use canoa::connection_layer::knowledge::{KnowledgeProviders, LoadedProvider};
use canoa::kb_provider::{KbHit, KbReadRequest, KbSearchRequest, MAX_LIMIT};
use coqui_acp_api::guatiao::{FromValue, Schema, ToValue};
use coqui_acp_api::mcp::ToolInfo;
use coqui_aos::inert;
use serde::{Deserialize, Serialize};

use crate::hub::Access;

/// How long a search or a read waits for a provider when `[host.kb] provider_seconds` does not say; a test does not wait that long.
pub(crate) const WAIT: Duration = if cfg!(test) {
    Duration::from_millis(500)
} else {
    Duration::from_secs(15)
};
/// The most characters of one hit's text the agent is given.
const MAX_HIT_CHARS: usize = 4000;
/// The name the index's own passages carry in the merged list.
pub(crate) const OWN: &str = "kb";
/// The tool that reads what a provider's hit names.
pub(crate) const READ_TOOL: &str = "kb_provider_read";

/// What a `kb_search` call asks, as far as the providers need it.
#[derive(FromValue, Debug, Default)]
#[map(crate = ::coqui_acp_api::guatiao)]
pub(crate) struct SearchArgs {
    query: Option<String>,
    top: Option<u64>,
    overlay: Option<String>,
    path: Option<String>,
    mode: Option<String>,
}

/// What a `kb_provider_read` call takes.
#[derive(FromValue, ToValue, Schema, Debug)]
#[map(crate = ::coqui_acp_api::guatiao)]
pub(crate) struct ReadArgs {
    /// The id of the provider that gave the hit.
    provider: String,
    /// The hit's reference.
    reference: String,
}

/// The result of coqui-aos's `kb_search`, as far as the merge reads it.
#[derive(Deserialize)]
pub(crate) struct Searched {
    #[serde(default)]
    results: Vec<Overlay>,
}

#[derive(Deserialize)]
struct Overlay {
    overlay: String,
    #[serde(default)]
    passages: Vec<Passage>,
}

#[derive(Deserialize)]
struct Passage {
    path: String,
    #[serde(default)]
    heading: String,
    from_line: u64,
    to_line: u64,
    score: f64,
    #[serde(default)]
    text: String,
}

/// What one provider asked did: how many hits it gave, or why not.
#[derive(Serialize)]
struct Status {
    provider: String,
    title: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    found: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    note: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
}

/// One entry of the merged list.
#[derive(Serialize)]
struct Merged {
    provider: String,
    title: String,
    reference: String,
    score: f64,
    /// The text; the index's own passages leave it to `results`, where it is.
    #[serde(skip_serializing_if = "Option::is_none")]
    text: Option<String>,
}

/// What the providers add to the result of a `kb_search`.
#[derive(Serialize)]
pub(crate) struct Extra {
    providers: Vec<Status>,
    #[serde(skip_serializing_if = "Option::is_none")]
    providers_note: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    hits: Option<Vec<Merged>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    hits_note: Option<String>,
}

/// What `kb_provider_read` answers.
#[derive(Serialize)]
pub(crate) struct Document {
    provider: String,
    reference: String,
    title: String,
    text: String,
}

/// What the index and the providers found, in the one list a merge orders.
struct Candidate {
    shown: String,
    entry: Merged,
}

impl Access {
    /// The providers this connection may search for a search that names `overlay`, or any overlay it applies when `None`. When
    /// `[host.kb.search]` names a loaded provider, that one alone.
    pub(crate) fn providers_for(&self, overlay: Option<&str>) -> Vec<LoadedProvider> {
        let applied: Vec<&str> = self
            .sources
            .iter()
            .map(|source| source.identity.as_str())
            .collect();
        let scope: Vec<&str> = overlay.map_or(applied, |name| vec![name]);
        let listed = self.builder.providers.list();
        let chosen = self
            .builder
            .search_choice
            .as_deref()
            .filter(|choice| listed.iter().any(|each| each.info.id == *choice));
        listed
            .into_iter()
            .filter(|each| each.info.serves(&scope))
            .filter(|each| chosen.is_none_or(|choice| each.info.id == choice))
            .collect()
    }

    /// The overlays of this connection that `provider` covers, which a search is told: all of its own when it is global.
    fn covered(&self, provider: &LoadedProvider, overlay: Option<&str>) -> Vec<String> {
        self.sources
            .iter()
            .map(|source| source.identity.clone())
            .filter(|name| overlay.is_none_or(|wanted| wanted == name))
            .filter(|name| {
                provider.info.overlays.is_empty()
                    || provider.info.overlays.iter().any(|tied| tied == name)
            })
            .collect()
    }
}

/// The hits a provider found and its note, or why it did not answer.
type Outcome = Result<(Vec<KbHit>, Option<String>), String>;

/// What one provider answered, or why it did not.
struct Asked {
    provider: LoadedProvider,
    outcome: Outcome,
}

/// Asks each of `providers` for `limit` hits of `query`, all at once, and waits for the answers until `provider_wait` is over.
fn ask(
    access: &Access,
    providers: Vec<LoadedProvider>,
    query: &str,
    limit: u32,
    overlay: Option<&str>,
) -> Vec<Asked> {
    let host: Arc<dyn KnowledgeProviders> = Arc::clone(&access.builder.providers);
    let (sender, receiver) = mpsc::channel::<(usize, Outcome)>();
    for (at, provider) in providers.iter().enumerate() {
        let mut request = KbSearchRequest::new(query, limit);
        request.overlays = access.covered(provider, overlay);
        let id = provider.info.id.clone();
        let host = Arc::clone(&host);
        let sender = sender.clone();
        // A provider that never answers keeps its thread; nothing waits for it.
        std::thread::spawn(move || {
            let outcome = host
                .search(&id, request)
                .map(|answer| (answer.hits, answer.note));
            let _ = sender.send((at, outcome));
        });
    }
    drop(sender);
    let wait = access.builder.provider_wait;
    let deadline = Instant::now() + wait;
    let mut outcomes: Vec<Option<Outcome>> = providers.iter().map(|_| None).collect();
    while outcomes.iter().any(Option::is_none) {
        let Some(left) = deadline.checked_duration_since(Instant::now()) else {
            break;
        };
        match receiver.recv_timeout(left) {
            Ok((at, outcome)) => outcomes[at] = Some(outcome),
            Err(_) => break,
        }
    }
    providers
        .into_iter()
        .zip(outcomes)
        .map(|(provider, outcome)| Asked {
            outcome: outcome.unwrap_or_else(|| {
                Err(format!(
                    "it did not answer within {} seconds",
                    wait.as_secs()
                ))
            }),
            provider,
        })
        .collect()
}

/// A hit as the agent is given it, or `None` when it cannot be made of what the provider said.
fn candidate(provider: &str, hit: KbHit) -> Option<Candidate> {
    if !hit.score.is_finite() || hit.reference.trim().is_empty() {
        return None;
    }
    let text: String = inert(&hit.text).chars().take(MAX_HIT_CHARS).collect();
    let title = inert(&hit.title);
    Some(Candidate {
        shown: format!("{title}: {text}"),
        entry: Merged {
            provider: provider.to_owned(),
            title,
            reference: inert(&hit.reference),
            score: hit.score.clamp(0.0, 1.0),
            text: Some(text),
        },
    })
}

/// The index's own passages of a `kb_search` result, as candidates: each overlay's scores are put from 0 to 1 by its best, since a
/// score is comparable only within one answer.
fn own(searched: &Searched) -> Vec<Candidate> {
    let mut found = Vec::new();
    for entry in &searched.results {
        let best = entry
            .passages
            .iter()
            .map(|passage| passage.score)
            .fold(0.0_f64, f64::max);
        for passage in &entry.passages {
            found.push(Candidate {
                shown: format!("{}: {}", passage.path, passage.text),
                entry: Merged {
                    provider: OWN.to_owned(),
                    title: if passage.heading.is_empty() {
                        passage.path.clone()
                    } else {
                        format!("{} > {}", passage.path, passage.heading)
                    },
                    reference: format!(
                        "{}:{}:{}-{}",
                        entry.overlay, passage.path, passage.from_line, passage.to_line
                    ),
                    score: if best > 0.0 {
                        passage.score / best
                    } else {
                        0.0
                    },
                    text: None,
                },
            });
        }
    }
    found
}

/// `pool` best first: by the model the person chose when the search may use it, else by score. The note says what happened.
fn merged(
    access: &Access,
    query: &str,
    mode: Option<&str>,
    top: usize,
    mut pool: Vec<Candidate>,
) -> (Vec<Candidate>, Option<String>) {
    pool.sort_by(|a, b| {
        b.entry
            .score
            .total_cmp(&a.entry.score)
            .then_with(|| a.entry.provider.cmp(&b.entry.provider))
            .then_with(|| a.entry.reference.cmp(&b.entry.reference))
    });
    let by_model = matches!(mode, None | Some("auto" | "llm"));
    let Some(ranker) = access.builder.ranker.as_ref().filter(|_| by_model) else {
        pool.truncate(top);
        return (pool, None);
    };
    pool.truncate(ranker.candidates.max(top));
    let texts: Vec<String> = pool.iter().map(|each| each.shown.clone()).collect();
    match ranker.order(&access.network, query, &texts) {
        Ok(order) if !order.is_empty() => {
            let mut slots: Vec<Option<Candidate>> = pool.into_iter().map(Some).collect();
            let mut ordered: Vec<Candidate> = Vec::with_capacity(slots.len());
            for number in order {
                if let Some(taken) = slots.get_mut(number).and_then(Option::take) {
                    ordered.push(taken);
                }
            }
            ordered.extend(slots.into_iter().flatten());
            let count = f64::from(u32::try_from(ordered.len()).unwrap_or(u32::MAX).max(1));
            for (rank, each) in ordered.iter_mut().enumerate() {
                each.entry.score = 1.0 - f64::from(u32::try_from(rank).unwrap_or(u32::MAX)) / count;
            }
            ordered.truncate(top);
            (ordered, Some(format!("ordered by {}", ranker.model())))
        }
        outcome => {
            let why = outcome
                .err()
                .unwrap_or_else(|| "the model ordered nothing".to_owned());
            pool.truncate(top);
            (
                pool,
                Some(format!(
                    "the model could not order them ({why}); ordered by score"
                )),
            )
        }
    }
}

/// What the providers this connection may search add to the result of a `kb_search`: `providers` (each one asked, with what it
/// found or why it did not answer) and `hits` (the index's passages and the providers' hits in one list, best first, each naming
/// its provider; the index's own passages carry no text there, since `results` has it). `None` when there is no provider to ask.
pub(crate) fn augment(
    access: &Access,
    arguments: &SearchArgs,
    searched: &Searched,
) -> Option<Extra> {
    let overlay = arguments.overlay.as_deref();
    let providers = access.providers_for(overlay);
    if providers.is_empty() {
        return None;
    }
    if arguments.path.is_some() {
        return Some(Extra {
            providers: Vec::new(),
            providers_note: Some(
                "a path limit names a file of an overlay: the knowledge providers were not searched"
                    .to_owned(),
            ),
            hits: None,
            hits_note: None,
        });
    }
    let query = arguments.query.as_deref().unwrap_or_default();
    let top = arguments
        .top
        .map_or(5, |top| usize::try_from(top).unwrap_or(usize::MAX));
    let limit = u32::try_from(top).unwrap_or(MAX_LIMIT).clamp(1, MAX_LIMIT);
    let mut pool = own(searched);
    let mut statuses = Vec::new();
    for asked in ask(access, providers, query, limit, overlay) {
        let id = asked.provider.info.id.clone();
        let mut status = Status {
            provider: id.clone(),
            title: asked.provider.info.title.clone(),
            found: None,
            note: None,
            error: None,
        };
        match asked.outcome {
            Ok((hits, note)) => {
                let mut kept: Vec<Candidate> = hits
                    .into_iter()
                    .filter_map(|hit| candidate(&id, hit))
                    .collect();
                kept.sort_by(|a, b| b.entry.score.total_cmp(&a.entry.score));
                kept.truncate(top);
                status.found = Some(kept.len());
                status.note = note.map(|note| inert(&note));
                pool.extend(kept);
            }
            Err(why) => {
                tracing::debug!(provider = id, "a knowledge provider is left out: {why}");
                status.error = Some(inert(&why));
            }
        }
        statuses.push(status);
    }
    let (ordered, note) = merged(access, query, arguments.mode.as_deref(), top, pool);
    Some(Extra {
        providers: statuses,
        providers_note: None,
        hits: Some(ordered.into_iter().map(|each| each.entry).collect()),
        hits_note: note.map(|note| inert(&note)),
    })
}

/// The tool that reads what a provider's hit names.
pub(crate) fn read_tool() -> Result<ToolInfo, String> {
    ToolInfo::taking::<ReadArgs>(
        READ_TOOL,
        "Reads the document a hit of a knowledge provider names, by the provider and the reference the search gave.",
    )
}

/// Whether a provider this connection may search reads documents, so the tool is offered.
pub(crate) fn reads(access: &Access) -> bool {
    access
        .providers_for(None)
        .iter()
        .any(|each| each.info.reads)
}

/// What `kb_provider_read` answers for `arguments`: the document, or why not.
pub(crate) fn read(access: &Access, arguments: ReadArgs) -> Result<Document, String> {
    let ReadArgs {
        provider,
        reference,
    } = arguments;
    if provider.is_empty() || reference.is_empty() {
        return Err("provider and reference are strings, and are required".to_owned());
    }
    let allowed = access
        .providers_for(None)
        .into_iter()
        .find(|each| each.info.id == provider)
        .ok_or_else(|| format!("this session has no knowledge provider {provider}"))?;
    if !allowed.info.reads {
        return Err(format!(
            "the knowledge provider {provider} does not read documents"
        ));
    }
    let host = Arc::clone(&access.builder.providers);
    let (sender, receiver) = mpsc::channel();
    let (id, asked) = (provider.clone(), reference.clone());
    std::thread::spawn(move || {
        let _ = sender.send(host.read(&id, KbReadRequest::new(asked)));
    });
    let document = receiver
        .recv_timeout(access.builder.provider_wait)
        .map_err(|_| format!("the knowledge provider {provider} did not answer in time"))??;
    Ok(Document {
        provider,
        reference,
        title: inert(&document.title),
        text: inert(&document.text),
    })
}
