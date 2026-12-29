#![doc = include_str!("../README.md")]
#![forbid(unsafe_code)]

use core::fmt;
use core::time::Duration;
use std::path::PathBuf;

use guacara_api::error::bad_value;
use guacara_api::guatiao::library::ProviderError;
use guacara_api::guatiao::{FromValue, Provider, Schema, ToValue, Value};
use guacara_api::{
    Answer as _, Caller, Host, Listed, Listing, Looked, Looking, Outcome, ProviderInfo, Read,
    Reading, Removing, SecretProvider, SettingUse, Writing, Written,
};
use guacara_link::{Dialer, Error, PeerId};

/// Which machine to ask. Unknown keys are refused.
#[derive(ToValue, FromValue, Schema, Debug, Clone, PartialEq, Eq, Default)]
#[map(default, deny_unknown_fields, crate = ::guacara_api::guatiao)]
pub struct RemoteSettings {
    /// Where it listens: `HOST:PORT`.
    #[schema(
        title = "Address",
        annotate("x-guacara-use", SettingUse::MACHINE_ADDRESS)
    )]
    pub address: String,
    /// Its id, `sha256:...`, as pairing with it gave. Another machine at that address is not asked.
    #[schema(title = "Id", annotate("x-guacara-use", SettingUse::MACHINE_ID))]
    pub peer: String,
    /// The file that holds this machine's own identity, made when it is not there. Absent, `guacara/identity.pem` in the
    /// user's configuration directory, which pairing uses too.
    #[schema(
        title = "This machine's identity",
        annotate("x-guacara-use", SettingUse::MACHINE_IDENTITY)
    )]
    pub identity: Option<PathBuf>,
}

/// A provider whose items are another machine's: the ones that machine lets this one use, each named
/// `<instance>/<item>` as it is there.
#[derive(Provider)]
#[provider(
    SecretProvider,
    config = RemoteSettings,
    id = "remote",
    name = "Another Guácara",
    crate = ::guacara_api::guatiao
)]
pub struct Remote {
    far: Dialer,
}

impl fmt::Debug for Remote {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Remote").finish_non_exhaustive()
    }
}

impl Remote {
    /// Asks the machine `far` connects to.
    #[must_use]
    pub fn over(far: Dialer) -> Self {
        Self { far }
    }
}

impl TryFrom<RemoteSettings> for Remote {
    type Error = ProviderError;

    fn try_from(settings: RemoteSettings) -> Result<Self, ProviderError> {
        if settings.address.is_empty() {
            return Err(bad_value("address: it is required, as HOST:PORT"));
        }
        let peer: PeerId = settings
            .peer
            .parse()
            .map_err(|_| bad_value("peer: it is not an id (sha256:...)"))?;
        Ok(Self::over(Dialer::to(
            settings.address,
            peer,
            settings.identity,
        )))
    }
}

/// How long the caller waits, when it said.
fn within(caller: &Caller) -> Option<Duration> {
    caller.deadline_ms.map(Duration::from_millis)
}

/// How an answer that did not come reads.
fn unanswered(error: &Error) -> (Outcome, String) {
    let outcome = match error {
        Error::Unreachable { .. } | Error::TimedOut => Outcome::Unreachable,
        Error::Refused { .. } | Error::NotProven { .. } => Outcome::Refused,
        _ => Outcome::Unavailable,
    };
    (outcome, error.to_string())
}

/// A lock at the other machine is not one this side can open, so it is not answered as this instance's own.
fn there(outcome: &mut Outcome, why: &mut Option<String>) {
    if *outcome == Outcome::Locked {
        *outcome = Outcome::Unavailable;
        *why = Some(match why.take() {
            Some(why) => format!("locked at the other machine: {why}"),
            None => "locked at the other machine".to_owned(),
        });
    }
}

/// The answer to a change, which is asked for once: a link that ended leaves open whether it was done.
fn changed(answer: Result<Written, Error>) -> Written {
    let mut written = answer.unwrap_or_else(|error| {
        let (outcome, mut why) = unanswered(&error);
        if outcome == Outcome::Unreachable {
            why.push_str("; if the other machine had the request already, it may have done it");
        }
        Written::not(outcome, why, None)
    });
    there(&mut written.outcome, &mut written.why);
    written
}

impl SecretProvider for Remote {
    fn describe(&self) -> Result<ProviderInfo, ProviderError> {
        let mut info = ProviderInfo::new("Another Guácara");
        info.description = Some("What a paired machine lets this one use".to_owned());
        info.can_list = true;
        info.can_look = true;
        // Whether this machine may is the other's to say, at each request.
        info.can_write = true;
        info.relays = true;
        Ok(info)
    }

    fn read(&self, request: Reading, _host: &dyn Host) -> Result<Value, ProviderError> {
        let within = within(&request.caller);
        let mut read = self
            .far
            .ask(|link| link.read(request.clone(), within))
            .unwrap_or_else(|error| {
                let (outcome, why) = unanswered(&error);
                Read::not(outcome, why)
            });
        there(&mut read.outcome, &mut read.why);
        read.to_answer()
    }

    fn list(&self, request: Listing, _host: &dyn Host) -> Result<Listed, ProviderError> {
        let within = within(&request.caller);
        let mut listed = self
            .far
            .ask(|link| link.list(request.clone(), within))
            .unwrap_or_else(|error| {
                let (outcome, why) = unanswered(&error);
                Listed::not(outcome, why)
            });
        there(&mut listed.outcome, &mut listed.why);
        Ok(listed)
    }

    fn look(&self, request: Looking, _host: &dyn Host) -> Result<Looked, ProviderError> {
        let within = within(&request.caller);
        let mut looked = self
            .far
            .ask(|link| link.look(request.clone(), within))
            .unwrap_or_else(|error| {
                let (outcome, why) = unanswered(&error);
                Looked::not(outcome, why)
            });
        there(&mut looked.outcome, &mut looked.why);
        Ok(looked)
    }

    fn write(&self, request: Writing, _host: &dyn Host) -> Result<Value, ProviderError> {
        let within = within(&request.caller);
        changed(self.far.ask_once(|link| link.write(request, within))).to_answer()
    }

    fn remove(&self, request: Removing, _host: &dyn Host) -> Result<Written, ProviderError> {
        let within = within(&request.caller);
        Ok(changed(
            self.far.ask_once(|link| link.remove(request, within)),
        ))
    }
}
