//! `assistant/info` and `assistant/open`: the person's one lasting conversation (`[host.assistant]`), the owner's alone. The
//! session itself, its kept id and the way it is made are `crate::assistant`; this is the control channel's side of it: the
//! configuration as it is now, and the member of a role that a new session starts on.

use crate::assistant::{Failure, Info, Opened, Seat};
use crate::config::Config;
use crate::options::limits::Endpoints;

use super::params::Refusal;
use super::{Control, REFUSED};

impl Control {
    /// `assistant/info` `{}`: whether canoa.cfg names an assistant, and which source and preset.
    pub(super) fn assistant_info(&self) -> Result<Info, Refusal> {
        let config = self.loaded_config()?;
        Ok(Info::of(config.assistant.as_ref()))
    }

    /// `assistant/open` `{}`: the assistant's session, made when the host has none running or kept.
    pub(super) fn assistant_open(&self) -> Result<Opened, Refusal> {
        let config = self.loaded_config()?;
        let assistant = self
            .assistant()
            .ok_or((REFUSED, "this host keeps no assistant".to_owned()))?;
        assistant
            .open(config.assistant.as_ref(), &|role| {
                self.assistant_seat(&config, role)
            })
            .map_err(|failure| match failure {
                Failure::NotConfigured => (
                    REFUSED,
                    format!(
                        "this host has no assistant: add [host.assistant] to {}, naming a role or a shared entry",
                        canoa::brand::CONFIG_FILE
                    ),
                ),
                Failure::Refused(why) => (REFUSED, why),
            })
    }

    /// Brings back the assistant's kept session when the host starts, so that it runs held before any client loads it by id.
    pub(crate) fn assistant_resume(&self) {
        let Some(assistant) = self.assistant() else {
            return;
        };
        let Ok(config) = self.loaded_config() else {
            return;
        };
        if config.assistant.is_none() {
            return;
        }
        if let Err(Failure::Refused(why)) = assistant.resume(config.assistant.as_ref()) {
            tracing::debug!("the assistant's kept session was not brought back: {why}");
        }
    }

    /// Where a new session of `role` runs: the member that has usage left, as `roles/resolve` says.
    fn assistant_seat(&self, config: &Config, role: &str) -> Result<Seat, String> {
        let (name, held) = config
            .roles
            .get_key_value(role)
            .ok_or_else(|| format!("no role called {role}"))?;
        let chosen = self
            .resolved(config, (name, held), (None, None), &Endpoints::default())
            .map_err(|(_, why)| why)?;
        let (_, member) = chosen.map_err(|none| none.message("member"))?;
        Ok(Seat {
            entry: member.agent,
            account: member.account,
            profile: member.profile,
            model: member.model,
            effort: member.effort,
        })
    }
}
