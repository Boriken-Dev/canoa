//! The sessions of an account that run on copies of its login: each is handed a login that works until its access token ends and
//! renews nothing, so that several share one login, and the host alone renews the kept one, ahead of that end, under the hold of who
//! renews. A renewed login is handed on as a new copy, by the way the kind says a running harness takes one.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "locks, channels and threads are std's"
)]

use std::path::PathBuf;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::thread;
use std::time::Duration;

use canoa::network::Network;
use canoa_guacara::Trouble;
use coqui_acp_api::guatiao::Status;
use coqui_acp_api::{
    AccountGrant, AccountKindInfo, AccountProvider, Credentials, ProcessSpawner as _, RenewRequest,
    SessionCopyRequest,
};
use time::OffsetDateTime;

use super::hold::Claim;
use super::matching::Runs;
use super::{Accounts, Held, Record, Refusal, credentials_of, instant, parts_of, place_login};
use crate::config::AccountConfig;

/// How long before the end of a login its renewal begins: a provider may renew only a login about to end.
const AHEAD: time::Duration = time::Duration::seconds(290);
/// How long after one that made nothing the next try comes, and the longest the clock is not looked at.
const AGAIN: Duration = Duration::from_secs(45);
const LOOK: Duration = Duration::from_secs(60);

/// How the copies stand.
#[derive(Default)]
struct Now {
    /// When the copies handed out last stop working, when they do.
    ends: Option<OffsetDateTime>,
    /// Why the last renewal made nothing.
    why: Option<String>,
    /// A renewed login the vault did not take yet: the one it has is spent, so this is kept before anything is renewed again.
    unsaved: Option<Record>,
}

/// The copies of one account's login that sessions here run on. The renewing ends with the last of them.
pub(crate) struct Copies {
    accounts: Weak<Accounts>,
    name: String,
    account: AccountConfig,
    harness: String,
    grant: AccountGrant,
    provider: Arc<dyn AccountProvider>,
    now: Mutex<Now>,
    /// Held by who renews, so that a session that needs a renewal and the thread do not both do it.
    renewing: Mutex<()>,
    /// Tells the thread of another end, and by its own end that nobody runs on a copy any more.
    moved: Mutex<Sender<()>>,
}

impl Accounts {
    /// The account `config` for one connection that runs on a copy of its login; `None` when it is to have the login itself: the
    /// person did not ask for copies, the kind has none, or the vault keeps no holds.
    pub(super) fn begin_copy(
        self: &Arc<Self>,
        name: &str,
        config: &AccountConfig,
        info: &AccountKindInfo,
        runs: Runs<'_>,
        holder: &str,
        grant: &AccountGrant,
    ) -> Result<Option<Held>, Refusal> {
        let id = &config.id;
        // A login no renewal replaces is shared as it is.
        if !config.keeping.session_copies || !info.rotates || runs.borrowed(config) {
            return Ok(None);
        }
        let Some(provider) = runs.provider else {
            return Ok(None);
        };
        if !self.place_of(config).vault.can_hold() {
            return Ok(None);
        }
        let record = self.login_of(id)?;
        let first = match copy_of(&**provider, grant, &record) {
            Ok(first) => first,
            Err(Not::Offered) => return Ok(None),
            Err(Not::Failed(why)) => return Err(Refusal::Login(why)),
        };
        let lease = self.lease(config, super::Way::Copy, holder)?;
        let copies = self.copies_for(name, config, runs.harness, grant, provider)?;
        copies.now().ends = first.1;
        let files = self.join(id, info, runs.harness);
        let mut held = Held::new(
            self,
            (name, config),
            grant.clone(),
            Some(lease),
            files,
            false,
        );
        held.copies = Some(Arc::clone(&copies));
        let dir = self.copies_dir(id);
        super::private::create_dir(&dir)
            .map_err(|error| Refusal::Store(format!("{}: {error}", dir.display())))?;
        if copies.is_ended() {
            copies.renew().map_err(|why| {
                Refusal::Login(format!(
                    "the login of account {name} could not be renewed: {why}"
                ))
            })?;
        }
        // Read again under the hold: another may have renewed it since.
        let record = self.login_of(id)?;
        let number = self.number_of(id, &record.revision);
        let credentials = copies.adopt(&record).map_err(Refusal::Login)?;
        held.grant = held
            .grant
            .clone()
            .credentials(credentials)
            .revision(number)
            .state_dir(dir.to_string_lossy().into_owned());
        self.follow(id);
        Ok(Some(held))
    }

    /// Where the sessions on copies of the login of `id` run: apart from the login's own, whose files a harness would use as they are.
    pub(super) fn copies_dir(&self, id: &str) -> PathBuf {
        self.account_dir(id).join("copies").join("state")
    }

    fn copies_for(
        &self,
        name: &str,
        config: &AccountConfig,
        harness: &str,
        grant: &AccountGrant,
        provider: &Arc<dyn AccountProvider>,
    ) -> Result<Arc<Copies>, Refusal> {
        let mut state = self.state();
        if let Some(copies) = state.copies.get(&config.id).and_then(Weak::upgrade) {
            return Ok(copies);
        }
        let (moved, hears) = channel();
        let copies = Arc::new(Copies {
            accounts: self.own.clone(),
            name: name.to_owned(),
            account: config.clone(),
            harness: harness.to_owned(),
            grant: grant.clone(),
            provider: Arc::clone(provider),
            now: Mutex::default(),
            renewing: Mutex::new(()),
            moved: Mutex::new(moved),
        });
        let of = Arc::downgrade(&copies);
        let network = Network::try_current();
        let renew = move || run(&of, &hears);
        thread::Builder::new()
            .name("canoa-renewal".to_owned())
            .spawn(move || match network {
                Some(network) => Network::within(network, renew),
                None => renew(),
            })
            .map_err(|error| Refusal::Store(error.to_string()))?;
        state
            .copies
            .insert(config.id.clone(), Arc::downgrade(&copies));
        Ok(copies)
    }
}

/// Renews ahead of the end, for as long as a session runs on a copy.
fn run(copies: &Weak<Copies>, hears: &Receiver<()>) {
    let mut wait = LOOK;
    loop {
        match hears.recv_timeout(wait) {
            Err(RecvTimeoutError::Disconnected) => return,
            Ok(()) | Err(RecvTimeoutError::Timeout) => {}
        }
        let Some(copies) = copies.upgrade() else {
            return;
        };
        let (ends, unsaved) = {
            let now = copies.now();
            (now.ends, now.unsaved.is_some())
        };
        let Some(ends) = ends else {
            wait = LOOK;
            continue;
        };
        let left = ends - AHEAD - OffsetDateTime::now_utc();
        if left.is_positive() && !unsaved {
            // Looked at each minute, since a computer that slept has not waited.
            wait = left.unsigned_abs().min(LOOK).max(Duration::from_millis(50));
            continue;
        }
        wait = match copies.renew() {
            Ok(()) => Duration::from_secs(1),
            Err(why) => {
                tracing::info!("account {} is not renewed yet: {why}", copies.account.id);
                AGAIN
            }
        };
    }
}

/// Why there is no copy.
enum Not {
    /// The kind has none.
    Offered,
    Failed(String),
}

/// A copy of `record` for a session, and its end.
fn copy_of(
    provider: &dyn AccountProvider,
    grant: &AccountGrant,
    record: &Record,
) -> Result<(Credentials, Option<OffsetDateTime>), Not> {
    let grant = grant.clone().credentials(credentials_of(record));
    match provider.session_copy(SessionCopyRequest::new(grant)) {
        Ok(copy) => Ok((
            copy.credentials.expose().clone(),
            instant(copy.expires_at.as_deref()),
        )),
        Err(error) if error.status == Status::GUATIAO_ERR_UNSUPPORTED => Err(Not::Offered),
        Err(error) => Err(Not::Failed(error.message().to_owned())),
    }
}

impl Copies {
    fn now(&self) -> MutexGuard<'_, Now> {
        self.now.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn is_ended(&self) -> bool {
        self.now()
            .ends
            .is_some_and(|ends| ends <= OffsetDateTime::now_utc())
    }

    /// What a person reads when the copies stopped working and no new login came; `None` while they work.
    pub(crate) fn ended(&self) -> Option<String> {
        if !self.is_ended() {
            return None;
        }
        let why = self.now().why.clone();
        let why = why.unwrap_or_else(|| "nobody renewed it yet".to_owned());
        Some(format!(
            "The login of account {} ended and could not be renewed: {why}. What was said is kept; this session goes on when the login is renewed.",
            self.name
        ))
    }

    /// Makes `record`, what the vault has now, the login the copies are of, and hands one to each running session that takes it.
    /// Answers the copy.
    pub(super) fn adopt(&self, record: &Record) -> Result<Credentials, String> {
        let (copy, ends) = match copy_of(&*self.provider, &self.grant, record) {
            Ok(copy) => copy,
            Err(Not::Failed(why)) => return Err(why),
            Err(Not::Offered) => return Err("this kind of login has no copies".to_owned()),
        };
        {
            let mut now = self.now();
            now.ends = ends;
            now.why = None;
        }
        if let Some(accounts) = self.accounts.upgrade() {
            accounts.hand_to(
                &self.account.id,
                &accounts.copies_dir(&self.account.id),
                &copy,
            );
        }
        let _ = self
            .moved
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .send(());
        Ok(copy)
    }

    /// Renews the kept login under the hold of who renews and hands the new one on; when somebody else did meanwhile, theirs.
    ///
    /// # Errors
    ///
    /// Why there is no new login, in words for the person.
    pub(crate) fn renew(&self) -> Result<(), String> {
        let _one = self.renewing.lock().unwrap_or_else(PoisonError::into_inner);
        let renewed = self.renewed();
        if let Err(why) = &renewed {
            self.now().why = Some(why.clone());
        }
        renewed
    }

    fn renewed(&self) -> Result<(), String> {
        let accounts = self
            .accounts
            .upgrade()
            .ok_or_else(|| "the host is ending".to_owned())?;
        let id = &self.account.id;
        let place = accounts.place(id);
        let claim = accounts
            .renewing(&place, "the renewal of a login")
            .map_err(|why| why.to_string())?;
        let unsaved = self.now().unsaved.take();
        if let Some(record) = unsaved {
            return self.keep(&accounts, record, claim.as_ref());
        }
        let mut record = accounts
            .login_of(id)
            .map_err(|refusal| refusal.client_reason())?;
        let known = self.now().ends;
        let ends = copy_of(&*self.provider, &self.grant, &record).ok();
        if ends.is_some_and(|(_, ends)| ends > known) {
            accounts.number_of(id, &record.revision);
            return self.adopt(&record).map(drop);
        }
        let dir = accounts.account_dir(id).join("renewal").join("state");
        super::private::create_dir(&dir).map_err(|error| error.to_string())?;
        let credentials = credentials_of(&record);
        let files = Arc::default();
        place_login(
            &dir,
            &self.harness,
            &self.account.kind,
            &credentials,
            &files,
        );
        let shown = dir.to_string_lossy().into_owned();
        let grant = self
            .grant
            .clone()
            .credentials(credentials)
            .revision(accounts.number_of(id, &record.revision))
            .state_dir(shown.clone());
        let spawner = super::Recording::new(Some(&shown), Arc::clone(&files), |_| {}).into_object();
        let report = self.provider.renew(RenewRequest::new(grant), spawner);
        let placed = core::mem::take(&mut *files.lock().unwrap_or_else(PoisonError::into_inner));
        super::spawner::remove_these(&dir, &placed);
        let report = report.map_err(|error| error.message().to_owned())?;
        let Some(renewed) = report.credentials else {
            return Err(report
                .not_renewed_because
                .unwrap_or_else(|| "nothing was renewed".to_owned()));
        };
        record.parts = parts_of(renewed.expose());
        record.expires_at = report.expires_at;
        record.needs_sign_in = false;
        self.keep(&accounts, record, claim.as_ref())
    }

    /// Keeps `record`, a login just renewed, and hands it on. One the vault does not take now works all the same, and is kept by the next
    /// try.
    fn keep(
        &self,
        accounts: &Accounts,
        record: Record,
        claim: Option<&Claim>,
    ) -> Result<(), String> {
        let id = &self.account.id;
        let _writing = accounts
            .writing
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        match accounts.keep(id, &record, claim.and_then(Claim::hold).as_ref()) {
            Ok(revision) => {
                tracing::info!("account {id} renewed: now revision {revision}");
                self.adopt(&record).map(drop)
            }
            // Somebody signed in again meanwhile: theirs is the login.
            Err(Trouble::Conflict) => {
                let record = accounts
                    .login_of(id)
                    .map_err(|refusal| refusal.client_reason())?;
                accounts.number_of(id, &record.revision);
                self.adopt(&record).map(drop)
            }
            Err(why) => {
                self.adopt(&record)?;
                self.now().unsaved = Some(record);
                Err(format!("the renewed login could not be kept: {why}"))
            }
        }
    }
}

#[cfg(test)]
pub(crate) mod tests;
