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
    SkillFile, ToolCall,
};
use coqui_acp_api::guatiao::library::ProviderError;
use coqui_acp_api::guatiao::{Provider, Status as Code};
use coqui_acp_api::mcp::ToolResult;

use crate::config::Config;
use crate::model::Changed;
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
            workspace: call
                .folder
                .as_deref()
                .map(workspace::key)
                .unwrap_or_default(),
        };
        let done = tools::run(&asks, &config, &who, &call, crate::now_ms());
        tell(&*host, &done.moved);
        Ok(Outcome::answered(&done.result.unwrap_or_else(|| {
            ToolResult::refused("the service gave no answer")
        })))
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

    fn control(
        &self,
        context: Context,
        call: ControlCall,
        _reach: &dyn HostReach,
    ) -> Result<ControlReply, ProviderError> {
        let host = host_of(&context)?;
        let (asks, _config) = match open(&*host) {
            Ok(opened) => opened,
            Err(why) => {
                return Ok(ControlReply::refused(
                    canoa::session_service::Refusal::Refused,
                    why,
                ));
            }
        };
        let handled = control::run(&asks, &call, crate::now_ms());
        tell(&*host, handled.moved.as_slice());
        Ok(handled.reply)
    }
}

use crate::control;

coqui_acp_api::guatiao::local_providers!(
    id = "canoa-asks",
    version = env!("CARGO_PKG_VERSION"),
    providers = [AsksService]
);
