//! The forwarded certificate as the portal shows it, matcher building, and pinned certificate enrolment for the portal.

use alloc::string::{String, ToString};
use alloc::sync::Arc;
use alloc::vec::Vec;

use coqui_access::guatiao::Value;
use coqui_access::guatiao::library::Registry;
use coqui_access::{AccountInfo, AccountPut, Accounts as AccountKind, Directory, Lookup};
use coqui_access_claims::forwarded::{Forwarded, PeerTrust, Proxies};
use coqui_access_kit::matcher::{MatchRule, Matcher, MatcherConfig};

use super::super::settings::Settings;
use super::super::signin::{CertificateStatus, Held, PinError, PinState, Presented, valid_user};
use super::Link;
use super::owners::{Owners, owner_of};

/// Where enrolled certificates are kept: a certificate provider's account kind, and its directory to say whose one is.
pub(super) struct PinStore {
    /// The provider's id, which the certificate steps it passed carry.
    pub(super) provider: String,
    pub(super) accounts: Arc<dyn AccountKind>,
    pub(super) directory: Arc<dyn Directory>,
    /// Whose each record is.
    pub(super) owners: Arc<Owners>,
    /// The files the provider's configuration keeps its records in, their locks and the folder they are made in.
    pub(super) files: Vec<std::path::PathBuf>,
}

/// The matcher `settings` describe: its rules, or coqui-access's defaults when it gives none.
pub(super) fn build_matcher(settings: &Settings) -> Result<Matcher, String> {
    let Some(rules) = &settings.matcher else {
        return Ok(Matcher::default());
    };
    let mut config = MatcherConfig::default();
    config.rule = rules
        .iter()
        .map(|rule| {
            let mut built = MatchRule::new(rule.by.clone(), rule.template.clone());
            if let Some(domain) = &rule.domain {
                built = built.domain(domain.clone());
            }
            if let Some(pins) = &rule.pins {
                built = built.pins(pins.clone());
            }
            if let Some(issuers) = &rule.issuer {
                built = built.issuer(issuers.clone());
            }
            built
        })
        .collect();
    Matcher::new(config).map_err(|error| format!("matcher: {error}"))
}

pub(super) fn pin_store(
    registry: &Registry,
    id: &str,
    config: &Value,
    link: &Link,
    files: Vec<std::path::PathBuf>,
) -> Result<PinStore, String> {
    let built = |why: String| format!("authenticators: {id}: {why}");
    let accounts: Arc<dyn AccountKind> = Arc::new(
        registry
            .offer::<dyn AccountKind>(id)
            .ok_or_else(|| built("no provider has that id".to_owned()))?
            .map_err(|_| {
                built("it keeps no accounts, so it cannot hold enrolled certificates".to_owned())
            })?
            .instantiate(config)
            .map_err(|error| built(error.to_string()))?,
    );
    let directory = link.directory.clone().ok_or_else(|| {
        built("it has no directory, so it cannot say whose a certificate is".to_owned())
    })?;
    let owners = link.owners.clone().ok_or_else(|| {
        built("it keeps no owner for its records (it has no `owned_only` setting), so an account made again under a name would inherit their certificate".to_owned())
    })?;
    Ok(PinStore {
        provider: id.to_owned(),
        accounts,
        directory,
        owners,
        files,
    })
}

/// What `headers` forward of a client certificate. They come from the proxy's own socket, which only the proxy reaches, so
/// its certificate header is believed: `Absent` when it sent none or an empty one, `Unreadable` when it was sent twice, is
/// longer than 16 KiB, holds more than 8 certificates or one that does not parse.
pub(super) fn forwarded(proxies: &Proxies, headers: &[(String, String)]) -> Forwarded {
    let pairs: Vec<(&str, &[u8])> = headers
        .iter()
        .map(|(name, value)| (name.as_str(), value.as_bytes()))
        .collect();
    proxies.read(PeerTrust::Trusted, &pairs).certificate
}

/// Seconds since the Unix epoch, which a certificate's dates are compared with.
pub(super) fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| {
            i64::try_from(since.as_secs()).unwrap_or(i64::MAX)
        })
}

/// The certificate `headers` forward, as the person is shown it: `Ok(None)` for none, `PinError::Unreadable` for one that
/// cannot be read.
pub(super) fn presented(
    proxies: &Proxies,
    headers: &[(String, String)],
) -> Result<Option<Presented>, PinError> {
    let certificate = match forwarded(proxies, headers) {
        Forwarded::Certificate(certificate) => certificate,
        Forwarded::Unreadable => return Err(PinError::Unreadable),
        _ => return Ok(None),
    };
    let map = certificate.leaf.to_map();
    let subject = map
        .get("subject")
        .and_then(|values| values.first())
        .cloned()
        .unwrap_or_default();
    Ok(Some(Presented {
        subject,
        fingerprint: certificate.fingerprint(),
        expired: certificate.expired(now()),
    }))
}

impl PinStore {
    pub(super) fn status(
        &self,
        proxies: &Proxies,
        user: &str,
        uid: u32,
        headers: &[(String, String)],
    ) -> CertificateStatus {
        let read = presented(proxies, headers);
        let unreadable = read.is_err();
        let presented = read.ok().flatten().map(|presented| {
            let state = match self.directory.lookup(Lookup {
                by: "certificate".to_owned(),
                value: presented.fingerprint.clone(),
                ..Lookup::default()
            }) {
                Ok(Some(person))
                    if person.name == user
                        && self
                            .owners
                            .fits(person.owner.as_deref(), &person.groups, user, uid) =>
                {
                    PinState::Yours
                }
                // Another name's: it does not sign this account in.
                Ok(Some(person)) if person.name != user => PinState::Another,
                // This name's from before the account was made again, or one that says nothing of whose it is: it opens
                // nothing, and enrolling it again replaces an earlier account's record (the provider refuses over the other).
                _ => PinState::Unpinned,
            };
            (presented, state)
        });
        // The record of this account's own: one kept under its name for another owner, or for none, is not.
        let (pinned, disabled) = self.accounts.accounts().map_or((false, false), |all| {
            all.iter()
                .find(|account| {
                    account.name == user
                        && self
                            .owners
                            .fits(account.owner.as_deref(), &account.groups, user, uid)
                })
                .map_or((false, false), |account| {
                    let disabled = account.disabled == Some(true);
                    (!disabled, disabled)
                })
        });
        CertificateStatus {
            presented,
            unreadable,
            pinned,
            disabled,
        }
    }

    pub(super) fn pin(
        &self,
        proxies: &Proxies,
        user: &str,
        uid: u32,
        headers: &[(String, String)],
    ) -> Result<(), PinError> {
        let presented = presented(proxies, headers)?.ok_or(PinError::NoCertificate)?;
        if presented.expired {
            return Err(PinError::Expired);
        }
        if !valid_user(user) {
            return Err(PinError::Failed("not an account name".to_owned()));
        }
        // One write: this certificate becomes the only one the account holds, an earlier account's record under the name is
        // replaced whole, and the provider refuses a record of this account an administrator disabled, one that says nothing
        // of whose it is, one it cannot read, and a certificate another account holds.
        self.accounts
            .put(AccountPut {
                name: user.to_owned(),
                secret: Some(presented.fingerprint),
                owner: Some(owner_of(user, uid)),
                only: true,
                ..AccountPut::default()
            })
            .map(drop)
            .map_err(|error| match Held::of(&error) {
                Some(Held::Others) => PinError::Taken,
                Some(Held::Disabled) => PinError::Disabled,
                Some(held) => PinError::Held(held),
                None => PinError::Failed(error.to_string()),
            })
    }

    /// Whether the certificate with `fingerprint` is the one pinned to the account `user` with `uid`, and not disabled.
    pub(super) fn holds(&self, user: &str, uid: u32, fingerprint: &str) -> Result<bool, PinError> {
        let found = self
            .directory
            .lookup(Lookup {
                by: "certificate".to_owned(),
                value: fingerprint.to_owned(),
                ..Lookup::default()
            })
            .map_err(|error| PinError::Failed(error.to_string()))?;
        let Some(person) = found else {
            return Ok(false);
        };
        if person.name != user
            || !self
                .owners
                .fits(person.owner.as_deref(), &person.groups, user, uid)
        {
            return Ok(false);
        }
        let all = self
            .accounts
            .accounts()
            .map_err(|error| PinError::Failed(error.to_string()))?;
        Ok(!all
            .iter()
            .any(|account| account.name == user && account.disabled == Some(true)))
    }

    pub(super) fn unpin(&self, user: &str, uid: u32) -> Result<bool, PinError> {
        let all = self
            .accounts
            .accounts()
            .map_err(|error| PinError::Failed(error.to_string()))?;
        unreadable_refused(&all, user)?;
        let Some(found) = all.iter().find(|account| account.name == user) else {
            return Ok(false);
        };
        if found.owner.is_none() && !self.owners.fits(None, &found.groups, user, uid) {
            return Err(PinError::Held(Held::Unowned));
        }
        // An earlier account's record under the name is not this one's to remove; it opens nothing for this one.
        if !self
            .owners
            .fits(found.owner.as_deref(), &found.groups, user, uid)
        {
            return Ok(false);
        }
        if found.disabled == Some(true) {
            return Err(PinError::Disabled);
        }
        self.accounts
            .remove(user.to_owned())
            .map(|()| true)
            .map_err(|error| PinError::Failed(error.to_string()))
    }
}

/// Refuses to change the pin of `user` while the provider holds a record under that name it cannot read: it may be a pin an
/// administrator disabled, and only an administrator replaces it (`canoa portal certificates remove`).
fn unreadable_refused(all: &[AccountInfo], user: &str) -> Result<(), PinError> {
    if all
        .iter()
        .any(|account| account.name == user && account.is_unreadable())
    {
        tracing::warn!(
            "the certificate kept under {user} cannot be read: it is not replaced until an administrator removes it (canoa portal certificates list)"
        );
        return Err(PinError::Held(Held::Unreadable));
    }
    Ok(())
}

/// One record of the certificate store as an administrator's listing shows it: never a fingerprint.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct PinEntry {
    /// The name the record is kept under: the account's, or the key of one that cannot be read.
    pub user: String,
    /// An administrator disabled it.
    pub disabled: bool,
    /// The provider holds it and cannot read it.
    pub unreadable: bool,
    /// It says nothing of whose it is: it opens nothing, and an administrator removes it.
    pub unowned: bool,
}

impl PinStore {
    /// Every record, for an administrator's listing.
    pub(super) fn list(&self) -> Result<Vec<PinEntry>, String> {
        Ok(self
            .accounts
            .accounts()
            .map_err(|error| error.to_string())?
            .into_iter()
            .map(|account| PinEntry {
                disabled: account.disabled == Some(true),
                unreadable: account.is_unreadable(),
                unowned: self.owners.says_nothing(&account),
                user: account.name,
            })
            .collect())
    }

    /// Takes the record kept under `name` away, disabled, unreadable or not: an administrator's. `false` when there was none.
    pub(super) fn remove(&self, name: &str) -> Result<bool, String> {
        match self.accounts.remove(name.to_owned()) {
            Ok(()) => Ok(true),
            Err(error) if error.status == coqui_access::guatiao::Status::GUATIAO_ERR_NOT_FOUND => {
                Ok(false)
            }
            Err(error) => Err(error.to_string()),
        }
    }
}
