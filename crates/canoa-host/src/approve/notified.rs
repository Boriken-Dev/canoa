//! The `notified` approver: a permission request put to the person's phone through a notifier that takes replies.
//!
//! The request goes out as a notice with an Allow and a Refuse button and a nonce of 128 random bits that only that notice holds. The
//! host then asks the notifier for the answer, and takes one only when it carries the nonce and only once. What the phone sees is
//! the tool's kind and name and the one-line title the entry's detail lets it see, never an option's id.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "the sent notices are kept behind std's lock"
)]

use canoa::reach::HostReach;
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, PoisonError};

use canoa::approver::{Answer, Approver, ApproverInfo, Authority, Request, Ticket};
use canoa::notifier::{Action, Notice, ReplyTo, SessionRef, Urgency};
use coqui_acp_api::guatiao::Status;
use coqui_acp_api::guatiao::library::ProviderError;

use crate::notify::Hub;
use crate::notify::directory::{BUILT_IN, Directory};
use crate::notify::words;

/// The id of the provider an entry names to ask through a notifier.
pub(crate) const ID: &str = "notified";

/// The action ids a reply carries.
const ALLOW: &str = "allow";
const REJECT: &str = "reject";

/// One request that waits for the phone.
struct Sent {
    directory: Arc<Directory>,
    /// The notifier provider that delivered it.
    provider: String,
    /// The settings it was delivered with, as JSON text.
    settings: String,
    /// The handle of the host's session services it was delivered with.
    services: Option<String>,
    delivery: String,
    nonce: String,
}

/// An approver that asks through the notifier `notifier`.
pub(crate) struct Notified {
    hub: Arc<Hub>,
    notifier: String,
    sent: Mutex<BTreeMap<String, Sent>>,
}

impl core::fmt::Debug for Notified {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Notified")
            .field("notifier", &self.notifier)
            .finish_non_exhaustive()
    }
}

fn problem(why: impl AsRef<str>) -> ProviderError {
    ProviderError::new(Status::GUATIAO_ERR_GONE, why.as_ref())
}

fn nonce() -> Result<String, ProviderError> {
    let mut random = [0_u8; 16];
    getrandom::fill(&mut random).map_err(|_| problem("no random numbers to make a nonce"))?;
    Ok(data_encoding::HEXLOWER.encode(&random))
}

fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| {
            i64::try_from(since.as_secs()).unwrap_or(i64::MAX)
        })
}

impl Notified {
    /// An approver that sends through `notifier`, which `hub` resolves each time a request is put to it.
    pub(crate) fn new(hub: Arc<Hub>, notifier: String) -> Self {
        Self {
            hub,
            notifier,
            sent: Mutex::new(BTreeMap::new()),
        }
    }

    fn sent(&self) -> std::sync::MutexGuard<'_, BTreeMap<String, Sent>> {
        self.sent.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The notice for `request`, with its two buttons and the nonce their answers carry.
    fn notice_of(&self, request: &Request, nonce: &str) -> Notice {
        let language = self.hub.language();
        let mut session = SessionRef::new(&request.session.id);
        session.title.clone_from(&request.session.title);
        session.agent = Some(request.session.agent.clone());
        let (title, body) = words::approval(&language, &session, &request.tool);
        let mut notice = Notice::new(&request.id, "permission", title, body, now());
        notice.session = Some(session);
        notice.urgency = Urgency::High;
        let (allow, reject) = words::buttons(&language);
        notice.actions = vec![Action::new(ALLOW, allow), Action::new(REJECT, reject)];
        notice.reply = Some(ReplyTo::new(nonce));
        notice
    }
}

impl Approver for Notified {
    fn describe(&self) -> Result<ApproverInfo, ProviderError> {
        let mut info = ApproverInfo::new("Phone", Authority::Person, false);
        info.help = Some(
            "Asks on your phone through a notifier, and takes the answer you give there."
                .to_owned(),
        );
        info.wants_detail = true;
        Ok(info)
    }

    fn ask(&self, request: Request, _reach: &dyn HostReach) -> Result<Answer, ProviderError> {
        let directory = self.hub.directory().map_err(problem)?;
        let resolved = directory.resolve(&self.notifier).map_err(problem)?;
        let offered = resolved.offered;
        if offered.origin == BUILT_IN || !offered.info.replies {
            return Err(problem(format!(
                "the notifier {} does not take answers, so it cannot be asked through",
                self.notifier
            )));
        }
        let nonce = nonce()?;
        let settings = serde_json::Value::Object(resolved.settings).to_string();
        let services = self.hub.services();
        let delivery = offered
            .send(
                settings.clone(),
                services.clone(),
                self.notice_of(&request, &nonce),
            )
            .map_err(problem)?;
        if !delivery.replies {
            // Nothing can come back: take the notice away rather than leave a button that does nothing.
            if let Err(why) = offered.withdraw(settings, services, delivery.id) {
                tracing::warn!(
                    notifier = self.notifier,
                    "a notice was not taken away: {why}"
                );
            }
            return Ok(Answer::abstain(
                "the notifier delivered the notice without a way to answer it",
            ));
        }
        let ticket = request.id;
        self.sent().insert(
            ticket.clone(),
            Sent {
                directory: Arc::clone(&directory),
                provider: offered.info.id.clone(),
                settings,
                services,
                delivery: delivery.id,
                nonce,
            },
        );
        Ok(Answer::waiting(ticket))
    }

    fn wait(&self, wait: Ticket, _reach: &dyn HostReach) -> Result<Answer, ProviderError> {
        let held = {
            let sent = self.sent();
            let Some(held) = sent.get(&wait.ticket) else {
                tracing::warn!(
                    notifier = self.notifier,
                    "an answer was asked for a request that is not waiting"
                );
                return Ok(Answer::abstain("this request is not waiting"));
            };
            (
                Arc::clone(&held.directory),
                held.provider.clone(),
                held.settings.clone(),
                held.services.clone(),
                held.delivery.clone(),
                held.nonce.clone(),
            )
        };
        let (directory, provider, settings, services, delivery, nonce) = held;
        let offered = directory
            .provider(&provider)
            .ok_or_else(|| problem("the notifier is no longer offered"))?;
        let Some(reply) = offered
            .reply(
                settings.clone(),
                services.clone(),
                delivery.clone(),
                wait.wait_ms,
            )
            .map_err(problem)?
        else {
            return Ok(Answer::waiting(wait.ticket));
        };
        if reply.nonce != nonce {
            tracing::warn!(
                notifier = self.notifier,
                "an answer with another nonce was dropped"
            );
            return Ok(Answer::waiting(wait.ticket));
        }
        let answer = match reply.action.as_str() {
            ALLOW => Answer::allow(),
            REJECT => Answer::reject(),
            _ => {
                tracing::warn!(
                    notifier = self.notifier,
                    "an answer that is neither allow nor refuse was dropped"
                );
                return Ok(Answer::waiting(wait.ticket));
            }
        };
        // An answer is taken once: the ticket is gone before the notice is taken from the phone.
        if self.sent().remove(&wait.ticket).is_none() {
            return Ok(Answer::abstain("this request was already answered"));
        }
        if let Err(why) = offered.withdraw(settings, services, delivery) {
            tracing::debug!(notifier = self.notifier, "a notice was not cleared: {why}");
        }
        Ok(answer.noted("answered on the phone"))
    }

    fn withdraw(&self, ticket: Ticket, _reach: &dyn HostReach) -> Result<(), ProviderError> {
        let Some(held) = self.sent().remove(&ticket.ticket) else {
            return Ok(());
        };
        let Some(offered) = held.directory.provider(&held.provider) else {
            return Ok(());
        };
        offered
            .withdraw(held.settings, held.services, held.delivery)
            .map_err(problem)
    }
}

#[cfg(test)]
mod tests;
