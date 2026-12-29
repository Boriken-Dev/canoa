//! The `asks` session service: the five tools for an agent's sessions and the control methods for the person.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "files are std's"
)]

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use canoa::reach::HostReach;
use canoa::session_service::{
    Context, ControlCall, ControlReply, Outcome, Resume, ServiceHost, ServiceInfo, SessionService,
    SkillFile, ToolCall, Waiting,
};
use coqui_acp_api::guatiao::library::ProviderError;
use coqui_acp_api::guatiao::{Provider, Status as Code};
use coqui_acp_api::mcp::ToolResult;

use crate::config::Config;
use crate::delivery;
use crate::model::{Author, Changed, ClaimSource, PersonAsk, PersonContinue, Sending, State};
use crate::store::{Asks, Stamp};
use crate::tools::{self, Who};
use crate::workspace;

/// The service's id: the key of its table (`[host.services.asks]`) and the namespace of its control methods.
pub const SERVICE: &str = "asks";
/// The MCP server a session is given, and the skill that says when to use it.
pub const SERVER_NAME: &str = tools::SERVER_NAME;
const SKILL: &str = include_str!("canoa-asks.md");
/// The push that says an ask moved.
const CHANGED: &str = "asks/changed";
/// The event of `[notifications]` that tells the person of asks left for them.
const LEFT: &str = "ask";

/// The asks service: what an agent leaves for the person, to its sessions.
#[derive(Default, Debug, Clone, Copy, Provider)]
#[provider(SessionService, id = "asks", crate = ::coqui_acp_api::guatiao)]
pub struct AsksService;

fn host_of(context: &Context) -> Result<Arc<dyn ServiceHost>, ProviderError> {
    canoa::session_service::host(context)
        .ok_or_else(|| ProviderError::new(Code::GUATIAO_ERR_GONE, "this host is gone"))
}

/// The database and the table of one call.
fn open(host: &dyn ServiceHost) -> Result<(Arc<Asks>, Config), String> {
    let config = Config::of(host)?;
    let dir = host.state_dir(SERVICE)?;
    Ok((Asks::open(&dir)?, config))
}

/// The revision of each ask that the standing host of a handle has said, by handle. A row that differs was written by another
/// program (`canoa mcp-asks`, `canoa asks`, a run), which told nobody.
static SAID: Mutex<BTreeMap<String, BTreeMap<String, i64>>> = Mutex::new(BTreeMap::new());

fn said() -> MutexGuard<'static, BTreeMap<String, BTreeMap<String, i64>>> {
    SAID.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Pushes to the windows that `each` happened; a host with none to tell has nothing to do.
fn publish(host: &dyn ServiceHost, each: &Changed) {
    let Ok(params) = canoa::typed::to_json(each) else {
        return;
    };
    if let Err(why) = host.publish(CHANGED, &params) {
        tracing::debug!("the asks that moved were not announced: {why}");
    }
}

/// Tells the windows of `context`'s host what this process made of the asks in `moved`.
fn tell(context: &Context, host: &dyn ServiceHost, moved: &[Changed]) {
    if let Some(known) = said().get_mut(&context.host) {
        for each in moved {
            known.insert(each.id.clone(), each.revision);
        }
    }
    for each in moved {
        publish(host, each);
    }
}

/// Has the host tell the person of the ask `id` that `who` left; what it says holds nothing of the ask.
fn left_for_person(host: &dyn ServiceHost, config: &Config, who: &Who, id: &str) {
    let mut waiting = Waiting::new(LEFT, who.session.clone(), id);
    waiting.agent.clone_from(&who.agent);
    waiting.open = Some(format!("ask={id}"));
    waiting.quiet_ms = config.notice_ms();
    host.waiting(&waiting);
}

/// The hosts a worker looks after, by handle.
static WORKERS: Mutex<BTreeSet<String>> = Mutex::new(BTreeSet::new());

/// Whether the host has a database of asks yet: the worker makes none for a home nobody left anything in.
fn has_store(host: &dyn ServiceHost) -> bool {
    host.state_dir(SERVICE)
        .is_ok_and(|dir| dir.join(crate::store::FILE).exists())
}

/// Opens the store, recovers the in-flight claims abandoned before `since_ms`, and snapshots the revisions already present so they
/// are not announced as news.
fn init_store(host: &dyn ServiceHost, since_ms: i64) -> Result<BTreeMap<String, i64>, String> {
    let (asks, _) = open(host)?;
    asks.recover(since_ms, crate::now_ms())
        .map_err(|why| format!("the asks could not be recovered: {why:?}"))?;
    let all = asks
        .stamps()
        .map_err(|why| format!("the asks could not be read: {why}"))?;
    Ok(all.iter().map(|ask| (ask.id(), ask.revision)).collect())
}

/// The longest the end of a host waits for its worker.
const ENDING: core::time::Duration = core::time::Duration::from_secs(2);

/// Starts the worker of `context`'s host if there is none: it looks at the asks on a timer, tells the windows and the person of
/// what another program wrote, and hands idle sessions the turn that carries what the person answered. It ends with the host, and
/// the host's end waits for it, so that the database it looks at is closed by then.
fn ensure_worker(context: &Context) {
    let handle = context.host.clone();
    let mut workers = WORKERS.lock().unwrap_or_else(PoisonError::into_inner);
    if workers.contains(&handle) {
        return;
    }
    let Some(host) = canoa::session_service::host(context) else {
        return;
    };
    // Run startup recovery before releasing the lock when the store is readable; on a transient storage error, still start the
    // worker so it retries initialization on later ticks.
    let since = crate::now_ms();
    let (known, recovered) = if has_store(&*host) {
        match init_store(&*host, since) {
            Ok(known) => (known, true),
            Err(why) => {
                tracing::warn!("the asks worker could not initialize its store yet: {why}");
                (BTreeMap::new(), false)
            }
        }
    } else {
        (BTreeMap::new(), true)
    };
    said().insert(handle.clone(), known);
    let looked_after = context.clone();
    let (end, ended) = std::sync::mpsc::channel::<()>();
    let (working, done) = std::sync::mpsc::channel::<()>();
    let spawned = std::thread::Builder::new()
        .name("canoa-asks".to_owned())
        .spawn(move || {
            // Held until the worker returns, which is what `done` reports.
            let _working = working;
            work(&looked_after, since, recovered, &ended);
            said().remove(&looked_after.host);
            WORKERS
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .remove(&looked_after.host);
        });
    match spawned {
        Ok(_) => {
            workers.insert(handle);
            canoa::session_service::when_gone(context, move |by| {
                drop(end);
                let left = by.map_or(ENDING, |by| {
                    ENDING.min(by.saturating_duration_since(std::time::Instant::now()))
                });
                if done.recv_timeout(left) == Err(std::sync::mpsc::RecvTimeoutError::Timeout) {
                    tracing::warn!(
                        "the asks' worker was still busy when the host ended: its database may stay open"
                    );
                }
            });
        }
        Err(why) => tracing::warn!("the asks' worker was not started: {why}"),
    }
}

/// Tells what another program did to the asks since the host last looked: the windows of each row that moved, and the person of
/// each new open one.
fn tell_of_others(context: &Context, host: &dyn ServiceHost, config: &Config, all: &[Stamp]) {
    let moved: Vec<(&Stamp, bool)> = {
        let mut said = said();
        let Some(known) = said.get_mut(&context.host) else {
            return;
        };
        all.iter()
            .filter_map(|ask| {
                let id = ask.id();
                let before = known.get(&id).copied();
                if before.is_some_and(|before| before >= ask.revision) {
                    return None;
                }
                known.insert(id, ask.revision);
                Some((ask, before.is_none()))
            })
            .collect()
    };
    for (ask, new) in moved {
        let by = if ask.person_rev == ask.revision {
            Author::Person
        } else {
            Author::Agent
        };
        publish(
            host,
            &Changed {
                id: ask.id(),
                revision: ask.revision,
                state: ask.state,
                by,
            },
        );
        if ask.state != State::Open {
            host.waiting_over(LEFT, &ask.id());
        } else if new {
            let who = Who {
                session: ask.session.clone(),
                workspace: ask.workspace.clone(),
                agent: ask.agent.clone(),
            };
            left_for_person(host, config, &who, &ask.id());
        }
    }
}

/// One look at the asks, on a thread of its own: a turn waits for its agent, and no other session's waits for that. The claim each
/// sending makes keeps two looks from sending one answer.
fn look(context: &Context) {
    let Some(host) = canoa::session_service::host(context) else {
        return;
    };
    let Ok((asks, config)) = open(&*host) else {
        return;
    };
    let moved = delivery::step(&*host, &asks, &config, crate::now_ms());
    tell(context, &*host, &moved);
}

/// Waits `tick` milliseconds, or less when the host ends meanwhile, which it answers.
fn host_ended(ended: &std::sync::mpsc::Receiver<()>, tick: u64) -> bool {
    ended.recv_timeout(core::time::Duration::from_millis(tick))
        != Err(std::sync::mpsc::RecvTimeoutError::Timeout)
}

fn work(context: &Context, since: i64, mut recovered: bool, ended: &std::sync::mpsc::Receiver<()>) {
    let mut looks: Vec<std::thread::JoinHandle<()>> = Vec::new();
    loop {
        let Some(host) = canoa::session_service::host(context) else {
            break;
        };
        looks.retain(|look| !look.is_finished());
        let mut tick = Config::of(&*host).map_or(1000, |config| config.tick());
        if !recovered {
            if has_store(&*host) {
                match init_store(&*host, since) {
                    Ok(snapshot) => {
                        if let Some(known) = said().get_mut(&context.host) {
                            for (id, rev) in snapshot {
                                known
                                    .entry(id)
                                    .and_modify(|cur| *cur = (*cur).max(rev))
                                    .or_insert(rev);
                            }
                        }
                        recovered = true;
                    }
                    Err(why) => {
                        tracing::debug!("the asks worker is still waiting on its store: {why}");
                        drop(host);
                        if host_ended(ended, tick) {
                            break;
                        }
                        continue;
                    }
                }
            } else {
                recovered = true;
            }
        }
        if has_store(&*host)
            && let Ok((asks, config)) = open(&*host)
        {
            tick = config.tick();
            match asks.recover_stale_external(crate::now_ms()) {
                Ok(expired) if !expired.is_empty() => {
                    let moved: Vec<Changed> = expired
                        .iter()
                        .map(|ask| Changed {
                            id: ask.id(),
                            revision: ask.revision,
                            state: ask.state,
                            by: Author::Agent,
                        })
                        .collect();
                    tell(context, &*host, &moved);
                }
                Ok(_) => {}
                Err(why) => tracing::warn!("stale external claims could not be recovered: {why:?}"),
            }
            match asks.stamps() {
                Ok(all) => {
                    tell_of_others(context, &*host, &config, &all);
                    if all
                        .iter()
                        .any(|ask| ask.waiting() && ask.sending == Sending::Idle)
                    {
                        let context = context.clone();
                        let spawned = std::thread::Builder::new()
                            .name("canoa-asks-look".to_owned())
                            .spawn(move || look(&context));
                        match spawned {
                            Ok(look) => looks.push(look),
                            Err(why) => tracing::debug!("the asks were not looked at: {why}"),
                        }
                    }
                }
                Err(why) => tracing::debug!("the asks could not be read: {why}"),
            }
        }
        drop(host);
        if host_ended(ended, tick) {
            break;
        }
    }
    // A look waits for its turn, which ends when the host's agents do.
    for look in looks {
        let _ = look.join();
    }
}

/// `asks/continue`: opens the session of an ask if it is closed and gives it what waits.
fn continue_now(
    context: &Context,
    host: &dyn ServiceHost,
    asks: &Asks,
    config: &Config,
    call: &ControlCall,
) -> ControlReply {
    use canoa::session_service::Refusal as Why;
    let params = match call.params::<PersonContinue>() {
        Ok(params) => params,
        Err(reply) => return reply,
    };
    let ask = match asks.get(&params.id) {
        Ok(Some(ask)) => ask,
        Ok(None) => return ControlReply::refused(Why::NotFound, "there is no such ask"),
        Err(why) => {
            return ControlReply::refused(
                Why::Refused,
                format!("the asks could not be read: {why}"),
            );
        }
    };
    if !(ask.waiting() && ask.sending == Sending::Idle) {
        return ControlReply::refused(
            Why::Refused,
            format!("the ask {} has no waiting answer to deliver", ask.id()),
        );
    }
    let Some(agent) = ask.agent.clone() else {
        return ControlReply::refused(
            Why::Refused,
            "the agent of this conversation was not recorded, so the host cannot open it",
        );
    };
    let folder = (!ask.workspace.is_empty()).then_some(ask.workspace.as_str());
    if let Err(why) = host.open_session(&agent, &ask.session, folder) {
        return ControlReply::refused(Why::Refused, why);
    }
    let words = delivery::Words::new(config.spanish());
    let moved = delivery::send(
        host,
        asks,
        config,
        &words,
        &agent,
        &ask.session,
        crate::now_ms(),
    );
    tell(context, host, &moved);
    match asks.get(&params.id) {
        Ok(Some(now)) => ControlReply::ok_with(&PersonAsk {
            ask: crate::model::AskView::from(&now),
        }),
        _ => ControlReply::refused(Why::Refused, "the ask could not be read again"),
    }
}

fn failed(why: &str) -> Outcome {
    Outcome::answered(&ToolResult::refused(why))
}

impl SessionService for AsksService {
    fn describe(&self) -> Result<ServiceInfo, ProviderError> {
        let mut info = ServiceInfo::new(SERVICE, "For you");
        info.server = Some(SERVER_NAME.to_owned());
        info.tools =
            tools::infos().map_err(|why| ProviderError::new(Code::GUATIAO_ERR_INTERNAL, &why))?;
        info.skill = Some(SERVER_NAME.to_owned());
        info.skill_files = vec![SkillFile::new(
            "SKILL.md",
            SKILL
                .replace("@SERVER@", SERVER_NAME)
                .replace("@PREFIX@", canoa::brand::SERVER_PREFIX)
                .replace("@SECRETS@", canoa::brand::SECRETS_SERVER),
        )];
        info.grant = Some(SERVICE.to_owned());
        info.in_runs = true;
        Ok(info)
    }

    fn serving(&self, context: Context, _reach: &dyn HostReach) -> Result<(), ProviderError> {
        ensure_worker(&context);
        Ok(())
    }

    fn offered(
        &self,
        context: Context,
        _reach: &dyn HostReach,
        _assistant: bool,
    ) -> Result<bool, ProviderError> {
        let Ok(host) = host_of(&context) else {
            return Ok(false);
        };
        // A host with no home has nowhere to keep asks, so it has none to give.
        Ok(host.state_dir(SERVICE).is_ok()
            && Config::of(&*host).is_ok_and(|config| config.offers_tools()))
    }

    fn call(
        &self,
        context: Context,
        call: ToolCall,
        _reach: &dyn HostReach,
    ) -> Result<Outcome, ProviderError> {
        let host = host_of(&context)?;
        // The answer is given to a session, so a call from none the host knows has nobody to give it to.
        let Some(session) = call.session.clone() else {
            return Ok(failed(
                "the host does not know which session this call is from, so it was not run",
            ));
        };
        let (asks, config) = match open(&*host) {
            Ok(opened) => opened,
            Err(why) => return Ok(failed(&why)),
        };
        let who = Who {
            session,
            agent: call.agent.clone(),
            workspace: call
                .folder
                .as_deref()
                .map(workspace::key)
                .unwrap_or_default(),
        };
        let source = if host.owns_state() {
            ClaimSource::Host
        } else {
            ClaimSource::External
        };
        let done = tools::run_as(&asks, &config, &who, source, &call, crate::now_ms());
        tell(&context, &*host, &done.moved);
        if let Some(id) = &done.added {
            left_for_person(&*host, &config, &who, id);
        }
        // One withdrawn before the person was told of it is not counted.
        for gone in done.moved.iter().filter(|each| each.state != State::Open) {
            host.waiting_over(LEFT, &gone.id);
        }
        let result = done
            .result
            .unwrap_or_else(|| ToolResult::refused("the service gave no answer"));
        Ok(Outcome::answered(&result).with_receipt(done.receipt))
    }

    fn resume(
        &self,
        _context: Context,
        _resume: Resume,
        _reach: &dyn HostReach,
    ) -> Result<Outcome, ProviderError> {
        // No tool of this service asks the person before it goes on: an ask is the question, and it never waits.
        Ok(failed("the question this answers is not one of the asks'"))
    }

    fn written(
        &self,
        context: Context,
        receipt: String,
        written: bool,
        _reach: &dyn HostReach,
    ) -> Result<(), ProviderError> {
        let host = host_of(&context)?;
        let (asks, _) = open(&*host).map_err(|why| {
            tracing::warn!("the asks delivery receipt could not be recorded: {why}");
            ProviderError::new(Code::GUATIAO_ERR_INTERNAL, &why)
        })?;
        let moved =
            tools::written_to_agent(&asks, &receipt, written, crate::now_ms()).map_err(|why| {
                tracing::warn!("{why}");
                ProviderError::new(Code::GUATIAO_ERR_INTERNAL, &why)
            })?;
        tell(&context, &*host, &moved);
        Ok(())
    }

    fn control(
        &self,
        context: Context,
        call: ControlCall,
        _reach: &dyn HostReach,
    ) -> Result<ControlReply, ProviderError> {
        let host = host_of(&context)?;
        let (asks, config) = match open(&*host) {
            Ok(opened) => opened,
            Err(why) => {
                return Ok(ControlReply::refused(
                    canoa::session_service::Refusal::Refused,
                    why,
                ));
            }
        };
        if call.method == "continue" {
            return Ok(continue_now(&context, &*host, &asks, &config, &call));
        }
        let handled = control::run(&asks, &call, crate::now_ms());
        tell(&context, &*host, handled.moved.as_slice());
        // What the person has had in hand is nothing to tell them of.
        if let Some(moved) = &handled.moved {
            host.waiting_over(LEFT, &moved.id);
        }
        Ok(handled.reply)
    }
}

use crate::control;

coqui_acp_api::guatiao::local_providers!(
    id = "canoa-asks",
    version = env!("CARGO_PKG_VERSION"),
    providers = [AsksService]
);
