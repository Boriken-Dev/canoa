//! Who uses an account's login and who renews it, as the vault that keeps the login says: a hold, short and extended for as long as
//! its holder lives, so that another computer that shares the vault sees it, and one whose holder died ends by itself.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "files, locks and threads are std's"
)]

use std::fs;
use std::path::Path;
use std::sync::{Arc, Condvar, Mutex, PoisonError, Weak};
use std::thread;
use std::time::Duration;

use canoa::network::Network;
use canoa_guacara::Trouble;
use canoa_guacara::hold::{Held as Answer, HoldAct, HoldPurpose, Holder, Holding};
use coqui_acp_api::guatiao::Secret;

use super::private;
use crate::secrets::handle::Handle;

/// How long a session's hold lasts unless it is extended: what another computer waits after this one was cut off.
const USE: Duration = Duration::from_secs(90);
/// The same for the hold of who renews.
const RENEW: Duration = Duration::from_secs(60);
/// The longest a renewal by somebody else is waited for: their hold ends by then.
pub(super) const RENEW_WAIT: Duration = Duration::from_secs(65);

/// Where a hold is asked for: the item `item` of a vault.
#[derive(Clone, Debug)]
pub(super) struct Place {
    pub(super) vault: Handle,
    pub(super) item: String,
}

/// What came of asking for a hold.
pub(super) enum Asked {
    /// It is taken; with everyone who holds the login now, this one included.
    Taken(Claim, Answer),
    /// Others hold it.
    Busy(Answer),
    /// The vault keeps no such login.
    Missing,
}

struct Shared {
    place: Place,
    purpose: HoldPurpose,
    name: String,
    lasts: Duration,
    /// The hold; none once it was given back.
    hold: Mutex<Option<Secret<String>>>,
    given_back: Condvar,
}

/// A hold, extended by a thread of its own until it is dropped, which gives it back.
pub(super) struct Claim(Arc<Shared>);

/// The hold of a [`Claim`] that somebody else has, as it is when asked for.
#[derive(Clone)]
pub(super) struct Token(Weak<Shared>);

impl Token {
    pub(super) fn hold(&self) -> Option<Secret<String>> {
        let shared = self.0.upgrade()?;
        let hold = shared.hold.lock().unwrap_or_else(PoisonError::into_inner);
        hold.clone()
    }
}

/// How a person reads who holds a login: what of Canoa's, on which computer.
pub(super) fn named(holder: &str) -> String {
    let computer = crate::native::computer_name().unwrap_or_else(|| "this computer".to_owned());
    format!(
        "{holder} ({} on {computer}, process {})",
        canoa::brand::NAME,
        std::process::id()
    )
}

/// The names of `holders`, for a refusal.
pub(super) fn names(holders: &[Holder]) -> String {
    let names: Vec<&str> = holders.iter().map(|holder| holder.name.as_str()).collect();
    if names.is_empty() {
        "another connection or command".to_owned()
    } else {
        names.join(", ")
    }
}

/// Those of `answer` that use the login.
pub(super) fn users(answer: &Answer) -> Vec<Holder> {
    let mut users = answer.holders.clone();
    users.retain(|holder| holder.purpose == HoldPurpose::Use);
    users
}

/// Who holds the login at `place`.
pub(super) fn see(place: &Place) -> Result<Answer, Trouble> {
    let see = Holding::new(&place.item, HoldAct::See, HoldPurpose::Use);
    place.vault.hold(&see, Duration::ZERO)
}

/// Ends the hold `id` of somebody else.
pub(super) fn free(place: &Place, id: &str) -> Result<(), Trouble> {
    let mut free = Holding::new(&place.item, HoldAct::Free, HoldPurpose::Use);
    free.id = Some(id.to_owned());
    place.vault.hold(&free, Duration::ZERO).map(drop)
}

fn taking(place: &Place, purpose: &HoldPurpose, name: &str, lasts: Duration) -> Holding {
    let mut take = Holding::new(&place.item, HoldAct::Take, purpose.clone());
    take.holder = Some(name.to_owned());
    take.seconds = Some(lasts.as_secs());
    take
}

/// Takes the login at `place` for `purpose` under `name`, waiting for at most `wait` while others have it.
pub(super) fn take(
    place: &Place,
    purpose: HoldPurpose,
    name: &str,
    wait: Duration,
) -> Result<Asked, Trouble> {
    use canoa_guacara::hold::Outcome;

    let lasts = if purpose == HoldPurpose::Renew {
        RENEW
    } else {
        USE
    };
    let mut answer = place
        .vault
        .hold(&taking(place, &purpose, name, lasts), wait)?;
    match answer.outcome {
        Outcome::Missing => return Ok(Asked::Missing),
        Outcome::Done => {}
        _ => return Ok(Asked::Busy(answer)),
    }
    let Some(hold) = answer.hold.take() else {
        return Err(Trouble::Failed("the vault gave no hold".to_owned()));
    };
    let shared = Arc::new(Shared {
        place: place.clone(),
        purpose,
        name: name.to_owned(),
        lasts,
        hold: Mutex::new(Some(hold)),
        given_back: Condvar::new(),
    });
    let extends = Arc::clone(&shared);
    let network = Network::try_current();
    let claim = Claim(shared);
    thread::Builder::new()
        .name("canoa-hold".to_owned())
        .spawn(move || match network {
            Some(network) => Network::within(network, || extends.keep()),
            None => extends.keep(),
        })
        .map_err(|error| Trouble::Failed(format!("the hold cannot be kept: {error}")))?;
    Ok(Asked::Taken(claim, answer))
}

impl Shared {
    /// Extends the hold until it is given back. One that ended meanwhile (this computer slept, or a person freed it) is taken again
    /// when nobody else has it.
    fn keep(&self) {
        let mut hold = self.hold.lock().unwrap_or_else(PoisonError::into_inner);
        let mut said = false;
        loop {
            let waited = self.given_back.wait_timeout(hold, self.lasts / 3);
            let waited = waited.unwrap_or_else(PoisonError::into_inner);
            hold = waited.0;
            let Some(held) = hold.clone() else { return };
            if !waited.1.timed_out() {
                continue;
            }
            match self.extend(held) {
                Ok(Some(again)) => {
                    *hold = Some(again);
                    said = false;
                }
                Ok(None) if !said => {
                    said = true;
                    tracing::warn!("{} no longer holds its login: another took it", self.name);
                }
                Err(why) if !said => {
                    said = true;
                    tracing::warn!("the hold of {} could not be extended: {why}", self.name);
                }
                _ => {}
            }
        }
    }

    fn extend(&self, held: Secret<String>) -> Result<Option<Secret<String>>, Trouble> {
        let mut extend = Holding::new(&self.place.item, HoldAct::Extend, self.purpose.clone());
        extend.seconds = Some(self.lasts.as_secs());
        let answer = self
            .place
            .vault
            .hold(&extend.naming(held), Duration::ZERO)?;
        if answer.outcome.is_done() {
            return Ok(answer.hold);
        }
        let take = taking(&self.place, &self.purpose, &self.name, self.lasts);
        Ok(self.place.vault.hold(&take, Duration::ZERO)?.hold)
    }
}

impl Claim {
    pub(super) fn token(&self) -> Token {
        Token(Arc::downgrade(&self.0))
    }

    /// The hold itself, which a write names.
    pub(super) fn hold(&self) -> Option<Secret<String>> {
        let hold = self.0.hold.lock();
        hold.unwrap_or_else(PoisonError::into_inner).clone()
    }
}

impl Drop for Claim {
    fn drop(&mut self) {
        let mut hold = self.0.hold.lock().unwrap_or_else(PoisonError::into_inner);
        let held = hold.take();
        drop(hold);
        self.0.given_back.notify_all();
        let Some(held) = held else { return };
        let place = &self.0.place;
        let end = Holding::new(&place.item, HoldAct::Release, self.0.purpose.clone()).naming(held);
        if let Err(why) = place.vault.hold(&end, Duration::ZERO) {
            tracing::info!(
                "the hold of {} was not given back and ends by itself: {why}",
                self.0.name
            );
        }
    }
}

/// The ids of the holds this home's programs took on one login, in a file beside the login's lock: when nobody on this computer has
/// that lock any more, a hold that is still there was left by a program that was killed, and is not waited for.
pub(super) struct Left<'a>(pub(super) &'a Path);

impl Left<'_> {
    fn ids(&self) -> Vec<String> {
        let text = fs::read_to_string(self.0.join("holds")).unwrap_or_default();
        text.lines().map(str::to_owned).collect()
    }

    /// Notes the hold just taken under `name`, one of `answer`'s.
    pub(super) fn note(&self, name: &str, answer: &Answer) {
        let mut ids = self.ids();
        let new = answer
            .holders
            .iter()
            .filter(|holder| holder.name == name && !ids.contains(&holder.id));
        let new: Vec<String> = new.map(|holder| holder.id.clone()).collect();
        ids.extend(new);
        let _ = private::write_file(&self.0.join("holds"), ids.join("\n").as_bytes());
    }

    /// Ends what is left, for who has the lock alone. True when there was any.
    pub(super) fn end(&self, place: &Place) -> bool {
        let ids = self.ids();
        for id in &ids {
            if let Err(why) = free(place, id) {
                tracing::info!("a hold a killed program left ends by itself: {why}");
            }
        }
        let _ = fs::remove_file(self.0.join("holds"));
        !ids.is_empty()
    }

    /// Forgets the notes, when every hold was given back.
    pub(super) fn clear(&self) {
        let _ = fs::remove_file(self.0.join("holds"));
    }
}

#[cfg(test)]
mod tests;
