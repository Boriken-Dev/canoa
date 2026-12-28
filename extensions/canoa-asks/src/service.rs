//! The `asks` session service: the five tools for an agent's sessions and the control methods for the person.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "files are std's"
)]

use std::sync::Arc;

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
use crate::model::{Changed, PersonAsk, PersonContinue, State};
use crate::store::Asks;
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

/// Tells the windows that `moved` happened; a host with none to tell has nothing to do.
fn tell(host: &dyn ServiceHost, moved: &[Changed]) {
    for each in moved {
        let Ok(params) = canoa::typed::to_json(each) else {
            continue;
        };
        if let Err(why) = host.publish(CHANGED, &params) {
            tracing::debug!("the asks that moved were not announced: {why}");
        }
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

/// The hosts a worker already looks after, by handle, the asks of each recovered before anything of this run sends.
static WORKERS: std::sync::Mutex<std::collections::BTreeSet<String>> =
    std::sync::Mutex::new(std::collections::BTreeSet::new());

/// Starts the worker of `context`'s host if there is none: it looks at the asks on a timer and hands idle sessions the turn that
/// carries what the person answered. It ends when the host is gone.
fn ensure_worker(context: &Context) {
    let handle = context.host.clone();
    let mut workers = WORKERS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if workers.contains(&handle) {
        return;
    }
    // Done before the lock is let go, so no sending of this run is taken for one the last run left.
    if let Some(host) = canoa::session_service::host(context)
        && let Ok((asks, _)) = open(&*host)
        && asks.recover(crate::now_ms()).is_err()
    {
        return;
    }
    let looked_after = context.clone();
    let spawned = std::thread::Builder::new()
        .name("canoa-asks".to_owned())
        .spawn(move || {
            work(&looked_after);
            WORKERS
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .remove(&looked_after.host);
        });
    match spawned {
        Ok(_) => {
            workers.insert(handle);
        }
        Err(why) => tracing::debug!("the asks' worker was not started: {why}"),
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
    tell(&*host, &moved);
}

fn work(context: &Context) {
    loop {
        let Some(host) = canoa::session_service::host(context) else {
            return;
        };
        let mut tick = 1000;
        if let Ok((asks, config)) = open(&*host) {
            tick = config.tick();
            if asks.to_send().is_ok_and(|waiting| !waiting.is_empty()) {
                let context = context.clone();
                let spawned = std::thread::Builder::new()
                    .name("canoa-asks-look".to_owned())
                    .spawn(move || look(&context));
                if let Err(why) = spawned {
                    tracing::debug!("the asks were not looked at: {why}");
                }
            }
        }
        drop(host);
        std::thread::sleep(core::time::Duration::from_millis(tick));
    }
}

/// `asks/continue`: opens the session of an ask if it is closed and gives it what waits.
fn continue_now(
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
    tell(host, &moved);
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
        Ok(info)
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
        // A session being opened is what an answer may be waiting for, after a restart of the host too.
        ensure_worker(&context);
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
        ensure_worker(&context);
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
        let done = tools::run(&asks, &config, &who, &call, crate::now_ms());
        tell(&*host, &done.moved);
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
        if let Ok((asks, _)) = open(&*host) {
            let moved = tools::written_to_agent(&asks, &receipt, written, crate::now_ms());
            tell(&*host, &moved);
        }
        Ok(())
    }

    fn control(
        &self,
        context: Context,
        call: ControlCall,
        _reach: &dyn HostReach,
    ) -> Result<ControlReply, ProviderError> {
        let host = host_of(&context)?;
        ensure_worker(&context);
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
            return Ok(continue_now(&*host, &asks, &config, &call));
        }
        let handled = control::run(&asks, &call, crate::now_ms());
        tell(&*host, handled.moved.as_slice());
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
