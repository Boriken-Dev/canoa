//! The knowledge providers (`kb_provider`) beside the overlays' own index: which ones a connection may search, the fan-out of a
//! `kb_search` to them, the merge of their hits with the index's passages and the `kb_provider_read` tool.
//!
//! A provider is tied to overlays by name (`KbProviderInfo::overlays`) or global. A connection may search a provider when it is
//! global or covers an overlay the connection applies; a search that names one `overlay` reaches the global providers and the ones
//! that cover it. A provider that errors, takes longer than [`WAIT`] or answers what a hit cannot be made of is left out of that
//! answer with a note; it never fails the search.

use alloc::sync::Arc;
use core::time::Duration;
use std::sync::mpsc;
use std::time::Instant;

use canoa::connection_layer::knowledge::{KnowledgeProviders, LoadedProvider};
use canoa::kb_provider::{KbHit, KbReadRequest, KbSearchRequest, MAX_LIMIT};
use coqui_aos::inert;
use serde_json::{Value, json};

use crate::hub::Access;

/// How long a search or a read waits for a provider; a test does not wait that long.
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

/// What the index and the providers found, in the one list a merge orders.
struct Candidate {
    /// `kb` for the index's own passages, else the provider's id.
    provider: String,
    title: String,
    reference: String,
    /// The text; the index's own passages leave it to `results`, where it is.
    text: Option<String>,
    score: f64,
    /// What the model that orders is shown.
    shown: String,
}

impl Candidate {
    fn value(&self) -> Value {
        let mut value = json!({
            "provider": self.provider,
            "title": self.title,
            "reference": self.reference,
            "score": self.score,
        });
        if let Some(text) = &self.text {
            value["text"] = json!(text);
        }
        value
    }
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

/// Asks each of `providers` for `limit` hits of `query`, all at once, and waits for the answers until [`WAIT`] is over.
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
    let deadline = Instant::now() + WAIT;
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
                    WAIT.as_secs()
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
        provider: provider.to_owned(),
        shown: format!("{title}: {text}"),
        title,
        reference: inert(&hit.reference),
        text: Some(text),
        score: hit.score.clamp(0.0, 1.0),
    })
}

/// The index's own passages of a `kb_search` result, as candidates: each overlay's scores are put from 0 to 1 by its best, since a
/// score is comparable only within one answer.
fn own(structured: &Value) -> Vec<Candidate> {
    let mut found = Vec::new();
    let results = structured["results"].as_array().into_iter().flatten();
    for entry in results {
        let overlay = entry["overlay"].as_str().unwrap_or_default();
        let passages = entry["passages"].as_array().cloned().unwrap_or_default();
        let best = passages
            .iter()
            .filter_map(|passage| passage["score"].as_f64())
            .fold(0.0_f64, f64::max);
        for passage in passages {
            let path = passage["path"].as_str().unwrap_or_default();
            let heading = passage["heading"].as_str().unwrap_or_default();
            let text = passage["text"].as_str().unwrap_or_default();
            let score = passage["score"].as_f64().unwrap_or(0.0);
            found.push(Candidate {
                provider: OWN.to_owned(),
                title: if heading.is_empty() {
                    path.to_owned()
                } else {
                    format!("{path} > {heading}")
                },
                reference: format!(
                    "{overlay}:{path}:{}-{}",
                    passage["from_line"], passage["to_line"]
                ),
                text: None,
                score: if best > 0.0 { score / best } else { 0.0 },
                shown: format!("{path}: {text}"),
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
        b.score
            .total_cmp(&a.score)
            .then_with(|| a.provider.cmp(&b.provider))
            .then_with(|| a.reference.cmp(&b.reference))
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
                each.score = 1.0 - f64::from(u32::try_from(rank).unwrap_or(u32::MAX)) / count;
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

/// Adds what the providers this connection may search found to the result of a `kb_search`: `providers` (each one asked, with what
/// it found or why it did not answer) and `hits` (the index's passages and the providers' hits in one list, best first, each naming
/// its provider; the index's own passages carry no text there, since `results` has it). A result with no provider to ask is left as
/// it is.
pub(crate) fn augment(access: &Access, arguments: &Value, structured: &mut Value) {
    let overlay = arguments.get("overlay").and_then(Value::as_str);
    let providers = access.providers_for(overlay);
    if providers.is_empty() {
        return;
    }
    if arguments.get("path").is_some_and(|path| !path.is_null()) {
        structured["providers"] = json!([]);
        structured["providers_note"] = json!(
            "a path limit names a file of an overlay: the knowledge providers were not searched"
        );
        return;
    }
    let query = arguments["query"].as_str().unwrap_or_default();
    let top = arguments
        .get("top")
        .and_then(Value::as_u64)
        .map_or(5, |top| usize::try_from(top).unwrap_or(usize::MAX));
    let limit = u32::try_from(top).unwrap_or(MAX_LIMIT).clamp(1, MAX_LIMIT);
    let mut pool = own(structured);
    let mut statuses = Vec::new();
    for asked in ask(access, providers, query, limit, overlay) {
        let id = asked.provider.info.id.clone();
        let mut status = json!({"provider": id, "title": asked.provider.info.title});
        match asked.outcome {
            Ok((hits, note)) => {
                let mut kept: Vec<Candidate> = hits
                    .into_iter()
                    .filter_map(|hit| candidate(&id, hit))
                    .collect();
                kept.sort_by(|a, b| b.score.total_cmp(&a.score));
                kept.truncate(top);
                status["found"] = json!(kept.len());
                if let Some(note) = note {
                    status["note"] = json!(inert(&note));
                }
                pool.extend(kept);
            }
            Err(why) => {
                tracing::debug!(provider = id, "a knowledge provider is left out: {why}");
                status["error"] = json!(inert(&why));
            }
        }
        statuses.push(status);
    }
    let mode = arguments.get("mode").and_then(Value::as_str);
    let (ordered, note) = merged(access, query, mode, top, pool);
    structured["providers"] = json!(statuses);
    structured["hits"] = Value::Array(ordered.iter().map(Candidate::value).collect());
    if let Some(note) = note {
        structured["hits_note"] = json!(inert(&note));
    }
}

/// The description of the tool that reads what a provider's hit names.
pub(crate) fn read_tool() -> Value {
    json!({
        "name": READ_TOOL,
        "description": "Reads the document a hit of a knowledge provider names, by the provider and the reference the search gave.",
        "inputSchema": {
            "type": "object",
            "properties": {
                "provider": {"type": "string", "description": "The id of the provider that gave the hit."},
                "reference": {"type": "string", "description": "The hit's reference."},
            },
            "required": ["provider", "reference"],
            "additionalProperties": false,
        },
    })
}

/// Whether a provider this connection may search reads documents, so the tool is offered.
pub(crate) fn reads(access: &Access) -> bool {
    access
        .providers_for(None)
        .iter()
        .any(|each| each.info.reads)
}

/// What `kb_provider_read` answers for `arguments`: the document, or why not.
pub(crate) fn read(access: &Access, arguments: &Value) -> Result<Value, String> {
    let field = |name: &str| {
        arguments
            .get(name)
            .and_then(Value::as_str)
            .filter(|text| !text.is_empty())
            .ok_or_else(|| format!("{name} is a string, and is required"))
    };
    let (provider, reference) = (field("provider")?, field("reference")?);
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
    let (id, reference) = (provider.to_owned(), reference.to_owned());
    std::thread::spawn(move || {
        let _ = sender.send(host.read(&id, KbReadRequest::new(reference)));
    });
    let document = receiver
        .recv_timeout(WAIT)
        .map_err(|_| format!("the knowledge provider {provider} did not answer in time"))??;
    Ok(json!({
        "provider": provider,
        "reference": arguments["reference"],
        "title": inert(&document.title),
        "text": inert(&document.text),
    }))
}
