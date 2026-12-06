//! `kb/offers` and `kb/test`: what can do the host's own model work (the `assist` service) and a try of a choice before it is saved.
//! The Settings page that chooses the matcher and the ranker of knowledge search is drawn from them.
//!
//! `kb/offers` lists, for each operation, every backend that serves it with where its text goes, how the person's canoa.cfg orders
//! them (`[assist.OPERATION]` `use` and `fallback`) and the harnesses the person could offer. The models of one offer are asked only
//! for the offer a call names, since listing them is a request to an account's service, and come back already split by what the
//! operation needs: the models that report the capability, and the ones that report none, which a typed id may still name.
//!
//! `kb/test` sends a small built-in sample (never the person's knowledge) through the chosen backend and says what came back and how
//! long it took.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "the control channel is std's"
)]

use std::time::{Duration, Instant};

use canoa::connection_layer::knowledge::KnowledgeProviders as _;
use canoa::network::Network;
use canoa::sdk::{EmbedRequest, models_for};
use serde_json::Value;

use super::accounts::Accounts;
use super::kb_rows::{
    Backend as BackendRow, Harness, HitRow, KbOffers, ModelRow, Models, OffersParams, OperationRow,
    Pool, ProviderRow, TestParams, Tried,
};
use super::params::{read, reply};
use super::{Caller, Grant, REFUSED, allow, bad};
use crate::assist::{Assist, Backend, Operation};
use crate::config::{Config, DEFAULT_CHOICE};

type Outcome = Result<Value, (i32, String)>;

/// The operations, in the order the page shows them.
const OPERATIONS: [(Operation, &str); 3] = [
    (Operation::Complete, "Answer a prompt"),
    (Operation::Embed, "Match by meaning"),
    (Operation::Rerank, "Put the best first"),
];

/// The sample `kb/test` embeds.
const EMBED_SAMPLE: [&str; 2] = ["a canoe on a river", "bread baking in the kitchen"];

/// The sample `kb/test` orders: the second passage answers the query.
const RANK_QUERY: &str = "How do I paddle a canoe straight?";
const RANK_SAMPLE: [&str; 3] = [
    "Bread is baked in a hot oven until the crust is brown.",
    "Hold the paddle low and stroke close to the side of the canoe so it keeps straight.",
    "A compiler turns source code into a program.",
];

/// What `kb/test` waits for a backend, when the call names no time.
const TEST_SECONDS: u64 = 30;

/// `kb/offers` and `kb/test`.
pub(super) fn call(
    accounts: Option<&Accounts>,
    live: Option<&std::sync::Arc<Assist>>,
    caller: &Caller,
    method: &str,
    params: &Value,
) -> Outcome {
    allow(caller, Grant::Accounts)?;
    let accounts =
        accounts.ok_or_else(|| (REFUSED, "this host does not manage accounts".to_owned()))?;
    let config = accounts.config()?;
    let from = Some((accounts.layers(), accounts.home_dir()));
    // canoa.cfg as it is now, not as it was when the host started: the page edits it, and the harnesses go through this host.
    let assist = match live {
        Some(live) => live.fresh(&config, from),
        None => Assist::of(&config, from),
    };
    let outcome = match method {
        "kb/offers" => offers(&assist, &config, params),
        "kb/test" => test_with(
            &assist,
            &crate::kb_providers::ProviderCatalog::of(&config),
            params,
        ),
        _ => Err((super::NO_METHOD, "this host has no such method".to_owned())),
    };
    // What the call started is not kept: the sessions of a test end with it.
    assist.close();
    outcome
}

/// The models `backend` lists for `operation`, split by whether they report what it needs.
fn models_of(backend: &dyn Backend, operation: Operation) -> Models {
    match backend.models(&Network::current()) {
        Ok(listing) => {
            let split = models_for(&listing.models, operation.capability());
            Models::Listed {
                listed: true,
                offered: split.offered.iter().map(ModelRow::from).collect(),
                unreported: split.unreported.iter().map(ModelRow::from).collect(),
            }
        }
        Err(failure) => Models::Failed {
            listed: false,
            why: failure.why,
        },
    }
}

/// `kb/offers` `{"offer"?}`.
pub(super) fn offers(assist: &Assist, config: &Config, params: &Value) -> Outcome {
    offers_with(
        assist,
        config,
        &crate::kb_providers::ProviderCatalog::of(config),
        params,
    )
}

/// As [`offers`], with the knowledge providers `catalog` lists.
pub(super) fn offers_with(
    assist: &Assist,
    config: &Config,
    catalog: &crate::kb_providers::ProviderCatalog,
    params: &Value,
) -> Outcome {
    let asked: OffersParams = read("kb/offers", params)?;
    Ok(offered_by(assist, config, catalog, &asked))
}

fn offered_by(
    assist: &Assist,
    config: &Config,
    catalog: &crate::kb_providers::ProviderCatalog,
    params: &OffersParams,
) -> Value {
    let wanted = params.offer.as_deref();
    let mut operations = Vec::new();
    for (operation, title) in OPERATIONS {
        let chosen = config.assist.operations.get(operation.name());
        let (asked, problem) = match assist.chain(operation, DEFAULT_CHOICE) {
            Ok(chain) => (
                chain
                    .iter()
                    .map(|backend| backend.id().to_owned())
                    .collect::<Vec<_>>(),
                None,
            ),
            Err(why) => (Vec::new(), Some(why)),
        };
        let offered: Vec<BackendRow> = assist
            .backends()
            .iter()
            .filter(|backend| backend.serves(operation))
            .map(|backend| BackendRow {
                id: backend.id().to_owned(),
                title: backend.title().to_owned(),
                kind: backend.kind().to_owned(),
                location: backend.location().to_owned(),
                address: backend.address().map(str::to_owned),
                models: (wanted == Some(backend.id()))
                    .then(|| models_of(backend.as_ref(), operation)),
            })
            .collect();
        operations.push(OperationRow {
            id: operation.name().to_owned(),
            title: title.to_owned(),
            capability: operation.capability().to_owned(),
            choice: chosen.and_then(|each| each.choice.clone()),
            fallback: chosen.map(|each| each.fallback.clone()).unwrap_or_default(),
            asked,
            problem,
            offers: offered,
        });
    }
    reply(&KbOffers {
        operations,
        harnesses: harnesses(config),
        providers: providers(catalog),
        pool: Pool {
            idle_seconds: config
                .assist
                .pool
                .idle_seconds
                .unwrap_or(crate::assist::DEFAULT_IDLE.as_secs()),
            max_sessions: config
                .assist
                .pool
                .max_sessions
                .unwrap_or(crate::assist::DEFAULT_SESSIONS),
        },
    })
}

/// The knowledge providers the libraries of `config` offer, which every knowledge search is also asked.
fn providers(catalog: &crate::kb_providers::ProviderCatalog) -> Vec<ProviderRow> {
    catalog
        .list()
        .into_iter()
        .map(|loaded| ProviderRow {
            id: loaded.info.id,
            title: loaded.info.title,
            help: loaded.info.help,
            overlays: loaded.info.overlays,
            reads: loaded.info.reads,
            origin: loaded.origin,
        })
        .collect()
}

/// The agents the person could offer as a harness backend, and the profiles and accounts each has.
fn harnesses(config: &Config) -> Vec<Harness> {
    config
        .entries
        .iter()
        .filter_map(|entry| {
            let (accounts, profiles) = match &entry.kind {
                crate::config::EntryKind::Harness {
                    accounts, profiles, ..
                } => (accounts.clone(), profiles.clone()),
                crate::config::EntryKind::Agent { profiles, .. } => (Vec::new(), profiles.clone()),
                _ => return None,
            };
            Some(Harness {
                source: entry.name.clone(),
                accounts,
                profiles,
            })
        })
        .collect()
}

/// `kb/test` `{"role": "embedder" | "ranker", "use"?, "model", "dimensions"?, "timeout_seconds"?}`: the sample through the backend, with no knowledge provider to try.
#[cfg(test)]
pub(super) fn test(assist: &std::sync::Arc<Assist>, params: &Value) -> Outcome {
    test_with(
        assist,
        &crate::kb_providers::ProviderCatalog::none(),
        params,
    )
}

/// As [`test`], with the knowledge providers `catalog` lists, which the role `provider` searches.
pub(super) fn test_with(
    assist: &std::sync::Arc<Assist>,
    catalog: &crate::kb_providers::ProviderCatalog,
    params: &Value,
) -> Outcome {
    let asked: TestParams = read("kb/test", params)?;
    if asked.role == "provider" {
        return try_provider(catalog, &asked);
    }
    tried(assist, &asked)
}

/// `kb/test` for the role `provider`: what the provider finds for the query, which is what a search by an agent would ask it, or
/// the document a `reference` names.
fn try_provider(catalog: &crate::kb_providers::ProviderCatalog, params: &TestParams) -> Outcome {
    let id = params
        .provider
        .as_deref()
        .filter(|id| !id.trim().is_empty())
        .ok_or_else(|| bad("provider is the knowledge provider to try"))?;
    let listed = catalog.list();
    let Some(loaded) = listed.iter().find(|each| each.info.id == id) else {
        return Err(bad(&format!("this host has no knowledge provider {id}")));
    };
    if let Some(reference) = params.reference.as_deref() {
        let started = Instant::now();
        let outcome = catalog.read(id, canoa::kb_provider::KbReadRequest::new(reference));
        let ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
        return Ok(reply(&match outcome {
            Ok(document) => Tried::Read {
                ok: true,
                provider: id.to_owned(),
                reference: reference.to_owned(),
                title: document.title,
                text: document.text,
                ms,
            },
            Err(why) => Tried::Failed { ok: false, why, ms },
        }));
    }
    let query = params.query.as_deref().unwrap_or("test");
    let mut request = canoa::kb_provider::KbSearchRequest::new(query, 5);
    request.overlays = loaded.info.overlays.clone();
    let started = Instant::now();
    let outcome = catalog.search(id, request);
    let ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
    Ok(reply(&match outcome {
        Ok(found) => Tried::Provided {
            ok: true,
            provider: id.to_owned(),
            hits: found
                .hits
                .into_iter()
                .map(|hit| HitRow {
                    title: hit.title,
                    text: hit.text,
                    reference: hit.reference,
                    score: hit.score,
                })
                .collect(),
            note: found.note,
            ms,
        },
        Err(why) => Tried::Failed { ok: false, why, ms },
    }))
}

fn tried(assist: &std::sync::Arc<Assist>, params: &TestParams) -> Outcome {
    let role = params.role.as_str();
    let choice = params.choice.as_deref().unwrap_or(DEFAULT_CHOICE);
    let model = params
        .model
        .as_deref()
        .filter(|model| !model.trim().is_empty())
        .ok_or_else(|| bad("model is the model to try"))?;
    let timeout = Duration::from_secs(
        params
            .timeout_seconds
            .filter(|seconds| *seconds > 0)
            .unwrap_or(TEST_SECONDS),
    );
    let network = Network::current();
    let started = Instant::now();
    let took = || u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
    match role {
        "embedder" => {
            let mut request = EmbedRequest::new(
                model,
                EMBED_SAMPLE.iter().map(|text| (*text).to_owned()).collect(),
            );
            request.dimensions = params.dimensions.and_then(|each| u32::try_from(each).ok());
            Ok(reply(
                &match assist.embed(&network, choice, request, timeout) {
                    Ok(done) => {
                        let length = done.value.vectors.first().map_or(0, Vec::len);
                        Tried::Embedded {
                            ok: length > 0 && done.value.vectors.len() == EMBED_SAMPLE.len(),
                            backend: done.backend,
                            model: model.to_owned(),
                            vectors: done.value.vectors.len(),
                            length,
                            ms: took(),
                        }
                    }
                    Err(why) => Tried::Failed {
                        ok: false,
                        why,
                        ms: took(),
                    },
                },
            ))
        }
        "ranker" => {
            let ranker = canoa_kb::Ranker::new(
                std::sync::Arc::new(crate::layers::AssistModels(std::sync::Arc::clone(assist))),
                choice,
                model,
                RANK_SAMPLE.len(),
                timeout,
                600,
            );
            let passages: Vec<String> = RANK_SAMPLE.iter().map(|text| (*text).to_owned()).collect();
            Ok(reply(
                &match ranker.order(&network, RANK_QUERY, &passages) {
                    Ok(order) => Tried::Ranked {
                        ok: true,
                        best_first: order.first() == Some(&1),
                        order,
                        native: assist.can(Operation::Rerank, choice),
                        model: model.to_owned(),
                        ms: took(),
                    },
                    Err(why) => Tried::Failed {
                        ok: false,
                        why,
                        ms: took(),
                    },
                },
            ))
        }
        _ => Err(bad("role is embedder, ranker or provider")),
    }
}
