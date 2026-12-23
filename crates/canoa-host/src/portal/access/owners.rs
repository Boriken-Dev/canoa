//! Whose a factor's record is: the owner the portal writes on each record it makes (`UID:NAME`, the text the system directory
//! gives a person as `Person::owner`), the one-time claim of the records made before owners were kept, and the check every
//! accepted answer goes through.
//!
//! A record is claimed from what it holds alone: a certificate's or passkey's name with the `uid:<n>` group the portal wrote on
//! it then, a code's key. Never from who holds the name now, or an account made again under it would inherit the record. A
//! record that says nothing of whose it is stays as it is, opens nothing, and is listed for an administrator to remove.

use alloc::string::{String, ToString};
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::time::Duration;
use std::sync::Mutex;
use std::time::Instant;

use coqui_access::guatiao::Status;
use coqui_access::{AccountInfo, AccountPut, Accounts as AccountKind, error};

use super::super::signin::{Kept, valid_user};
use super::codes::split_key;

/// The group a record made before owners were kept carries to name the user id its account had then.
const UID_MARKER: &str = "uid:";

/// How long a claim that could not reach the provider's table waits before it is tried again.
const RETRY: Duration = Duration::from_secs(60);

/// Whose a record is, in the one text the portal writes and compares: the account's user id and name, `1000:ana`. The system
/// directory gives a person the same text as `Person::owner`, so an account made again under the same name or the same id is
/// another owner.
pub(crate) fn owner_of(user: &str, uid: u32) -> String {
    format!("{uid}:{user}")
}

/// The user id the `uid:<n>` group of a record made before owners were kept names.
fn marked_uid(groups: &[String]) -> Option<u32> {
    groups
        .iter()
        .find_map(|group| group.strip_prefix(UID_MARKER))
        .and_then(|marker| marker.parse().ok())
}

/// The owner a record names by what it holds, when it names one: a code's key, or a certificate's or passkey's name with its
/// `uid:<n>` group.
fn claimable(kept: Kept, record: &AccountInfo) -> Option<String> {
    match kept {
        Kept::Code => split_key(&record.name).map(|(uid, user)| owner_of(user, uid)),
        _ => marked_uid(&record.groups)
            .filter(|_| valid_user(&record.name))
            .map(|uid| owner_of(&record.name, uid)),
    }
}

/// Where the claim of a provider's records stands.
enum Claim {
    /// Every record that names its owner carries it: an answer is compared by owner alone.
    Done,
    /// As [`Claim::Done`], but for records that could not be read: the claim is made again, in case they can be since.
    Partly { tried: Instant },
    /// The table could not be reached; until a claim goes through, a record with no owner is judged by its `uid:<n>` group.
    Pending { tried: Option<Instant> },
}

/// A provider that keeps an owner for each record, its claim and its check.
pub(super) struct Owners {
    kept: Kept,
    accounts: Arc<dyn AccountKind>,
    claim: Mutex<Claim>,
}

/// What a claim left: the records that say nothing of whose they are.
#[derive(Debug, Default)]
pub(super) struct Claimed {
    /// The keys of records that name no owner and cannot be claimed.
    pub(super) unowned: Vec<String>,
    /// Whether a record could not be read, so that whose it is is not known yet.
    unread: bool,
}

impl Owners {
    /// What the provider keeps.
    pub(super) const fn kept(&self) -> Kept {
        self.kept
    }

    /// Whether `record` names no owner and holds nothing to claim one from: it opens nothing, and an administrator removes it.
    pub(super) fn says_nothing(&self, record: &AccountInfo) -> bool {
        record.owner.is_none() && !record.is_unreadable() && claimable(self.kept, record).is_none()
    }

    pub(super) fn new(kept: Kept, accounts: Arc<dyn AccountKind>) -> Arc<Self> {
        Arc::new(Self {
            kept,
            accounts,
            claim: Mutex::new(Claim::Pending { tried: None }),
        })
    }

    /// Writes the owner of each record made before owners were kept onto it, from the record alone. `Err` when the table could
    /// not be reached: the provider keeps the group's check, and the claim is tried again at its next use.
    ///
    /// # Errors
    ///
    /// The provider's answer, for the log.
    pub(super) fn claim(&self) -> Result<Claimed, String> {
        let mut state = self
            .claim
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let outcome = self.claim_all();
        *state = match outcome {
            Ok(Claimed { unread: true, .. }) => Claim::Partly {
                tried: Instant::now(),
            },
            Ok(_) => Claim::Done,
            Err(_) => Claim::Pending {
                tried: Some(Instant::now()),
            },
        };
        outcome
    }

    fn claim_all(&self) -> Result<Claimed, String> {
        let mut left = Claimed::default();
        let all = self
            .accounts
            .accounts()
            .map_err(|error| error.to_string())?;
        for record in all.iter().filter(|record| record.owner.is_none()) {
            if record.is_unreadable() {
                left.unread = true;
                continue;
            }
            let Some(owner) = claimable(self.kept, record) else {
                left.unowned.push(record.name.clone());
                continue;
            };
            match self.accounts.put(AccountPut {
                name: record.name.clone(),
                owner: Some(owner),
                claim: true,
                ..AccountPut::default()
            }) {
                Ok(_) => {}
                Err(error) if error::is_unreadable(&error) => left.unread = true,
                // Gone, or claimed by another meanwhile.
                Err(error)
                    if error.status == Status::GUATIAO_ERR_NOT_FOUND
                        || error::is_others(&error) => {}
                Err(error) if error.status == Status::GUATIAO_ERR_BAD_VALUE => {
                    tracing::warn!(
                        "the {} record kept under {} cannot be claimed: {error}",
                        kind(self.kept),
                        record.name
                    );
                    left.unowned.push(record.name.clone());
                }
                Err(error) => return Err(error.to_string()),
            }
        }
        Ok(left)
    }

    /// Tries the claim again when it could not reach the table or read every record, at most once a minute. Asked before the provider is: with
    /// `owned_only` it refuses a record that names no owner, so an answer of one never comes to be compared.
    pub(super) fn again(&self) {
        let due = match &*self
            .claim
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
        {
            Claim::Done => false,
            Claim::Partly { tried } => tried.elapsed() >= RETRY,
            Claim::Pending { tried } => tried.is_none_or(|at| at.elapsed() >= RETRY),
        };
        if due && let Err(why) = self.claim() {
            tracing::warn!(
                "the {} records' owners could not be written: {why}; a record with no owner is judged by its group until they are",
                kind(self.kept)
            );
        }
    }

    /// Whether a record that says it is `owner` (none when it says nothing) and carries `groups` is the account `user` with
    /// `uid`: its owner, and nobody else's. A record with no owner is nobody's once the claim went through; before it, the
    /// record's `uid:<n>` group must name `uid` (a code's key already names the account, so the caller found it by that).
    pub(super) fn fits(
        &self,
        owner: Option<&str>,
        groups: &[String],
        user: &str,
        uid: u32,
    ) -> bool {
        if let Some(owner) = owner {
            return owner == owner_of(user, uid);
        }
        self.again();
        match &*self
            .claim
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
        {
            Claim::Done | Claim::Partly { .. } => false,
            Claim::Pending { .. } => match self.kept {
                Kept::Code => true,
                _ => marked_uid(groups) == Some(uid),
            },
        }
    }

    /// Lets the next use try the claim again without the wait.
    #[cfg(test)]
    pub(super) fn due(&self) {
        let long_ago = Instant::now()
            .checked_sub(RETRY)
            .expect("a clock past a minute");
        let mut state = self.claim.lock().expect("the claim");
        if let Claim::Partly { tried } = &mut *state {
            *tried = long_ago;
        }
    }

    /// The keys of the records that name no owner and cannot be claimed, for an administrator's listing.
    ///
    /// # Errors
    ///
    /// The provider's answer when it cannot list its records.
    pub(super) fn unowned(&self) -> Result<Vec<String>, String> {
        Ok(self
            .accounts
            .accounts()
            .map_err(|error| error.to_string())?
            .into_iter()
            .filter(|record| self.says_nothing(record))
            .map(|record| record.name)
            .collect())
    }
}

/// The word the log uses for what a provider keeps.
pub(super) const fn kind(kept: Kept) -> &'static str {
    match kept {
        Kept::Code => "code",
        Kept::Passkey => "passkey",
        _ => "certificate",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(name: &str, groups: &[&str]) -> AccountInfo {
        AccountInfo {
            name: name.to_owned(),
            groups: groups.iter().map(|group| (*group).to_string()).collect(),
            ..AccountInfo::default()
        }
    }

    #[test]
    fn a_record_is_claimed_from_what_it_holds_and_from_nothing_else() {
        assert_eq!(owner_of("ana", 1000), "1000:ana");
        assert_eq!(
            claimable(Kept::Certificate, &record("ana", &["staff", "uid:1000"])),
            Some("1000:ana".to_owned())
        );
        assert_eq!(
            claimable(Kept::Passkey, &record("ana", &["uid:1001"])),
            Some("1001:ana".to_owned())
        );
        assert_eq!(
            claimable(Kept::Code, &record("1000:ana", &[])),
            Some("1000:ana".to_owned())
        );
        // Nothing to say whose it is: no group, a group that is no user id, a name no account can have, a key that is no code's.
        assert_eq!(claimable(Kept::Certificate, &record("ana", &[])), None);
        assert_eq!(claimable(Kept::Passkey, &record("ana", &["uid:ana"])), None);
        assert_eq!(
            claimable(Kept::Certificate, &record("1ana", &["uid:1000"])),
            None
        );
        assert_eq!(claimable(Kept::Code, &record("ana", &[])), None);
    }
}
