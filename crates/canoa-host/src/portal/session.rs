//! Signed-in browsers, the sign-ins waiting for a next step, passkey challenges and Office hand-offs.

use alloc::sync::Arc;
use core::time::Duration;
use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};
use std::thread;
use std::time::Instant;

use coqui_access::guatiao::{FromValue, ToValue, Value};
use coqui_access::{Factor, Offer, SignInDecision};
use coqui_access_kit::flow::{self, Flow, FlowLimits, Found, Next, Trying, WaitingRecord};
use coqui_access_kit::session::{
    self as kit, Checked, Marks, SessionError, SessionLimits, SessionRecord, SignedIn,
    StandingSession, Which,
};
use coqui_access_kit::table::{Keyed as _, MemoryTable, Table};

use super::access::owner_of;
use super::policy;
use super::signin::valid_user;
use sha2::{Digest, Sha256};

/// A signed-in user.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Session {
    /// The account's name as the system spells it; a valid user name, so it makes a unit and a path.
    pub user: String,
    /// The account's user id: whose process must be at the other end of the sockets this session is given.
    pub uid: u32,
    /// What names this session to its relays, so that ending it ends them; it opens nothing on its own.
    pub id: String,
    /// When a password signed this session in, in seconds since the epoch, typed with the certificate `fingerprint` names
    /// offered (with none, when it names none); `None` when no password step did or it was typed with another certificate.
    pub password_at: Option<i64>,
    /// The fingerprint of the certificate the sign-in carried: the certificate step's own when one passed, else the one the
    /// password's request carried; what a pin from this session may be.
    pub fingerprint: Option<String>,
    /// Whether the certificate step's certificate was pinned by its fingerprint when that step passed: `Some(true)` is checked
    /// again at each use and ends with its pin, `Some(false)` was accepted otherwise (a pinned key, a certificate authority) and
    /// is not, `None` says nothing (no certificate step, or a session opened before the mark was kept) and is checked.
    pub certificate_pinned: Option<bool>,
    /// The steps that signed it in, which the sign-in policy is asked about again each time it is used.
    pub done: Vec<Factor>,
    /// When the one-time code that signed it in was set up, if one did: the session ends when the account's code is not that one.
    pub code_made: Option<i64>,
    /// The id of the passkey that signed it in, if one did: the session ends when the account no longer holds that passkey.
    pub passkey: Option<String>,
}

/// What a finished sign-in leaves its session with.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Made {
    /// When a password step passed, in seconds since the epoch.
    pub password_at: Option<i64>,
    /// The fingerprint of the certificate the sign-in carried.
    pub fingerprint: Option<String>,
    /// Whether that certificate's step was accepted by a pin of its fingerprint, as asked when that step passed.
    pub certificate_pinned: Option<bool>,
    /// The steps that passed.
    pub done: Vec<Factor>,
    /// When the one-time code that passed was set up.
    pub code_made: Option<i64>,
    /// The id of the passkey that passed.
    pub passkey: Option<String>,
}

fn digest(token: &str) -> [u8; 32] {
    Sha256::digest(token.as_bytes()).into()
}

/// Seconds since the epoch.
pub fn unix_now() -> i64 {
    coqui_access_kit::table::unix_now()
}

/// The account a session's person names: `uid:name`, as [`owner_of`] writes it.
fn account_of(person: &str) -> Option<(u32, &str)> {
    let (uid, user) = person.split_once(':')?;
    let uid = uid.parse().ok()?;
    valid_user(user).then_some((uid, user))
}

/// The sessions of signed-in browsers, kept as the shared sessions over a table of the portal's database: the browser holds
/// `<id>.<secret>`, the table the secret's digest. Sessions last `session_seconds` from sign-in and outlive a restart of the
/// portal; what each stands on is asked again at each use.
pub struct Sessions {
    kept: Arc<kit::Sessions>,
    table: Arc<dyn Table<SessionRecord>>,
    limit: usize,
    per_user: usize,
    /// Set, every read and write of the table fails, as a database that cannot be reached does.
    #[cfg(test)]
    pub(super) broken: Arc<core::sync::atomic::AtomicBool>,
}

/// The sessions' table with a switch that makes it fail, for the tests of a database that cannot be reached.
#[cfg(test)]
struct Breakable {
    inner: Arc<dyn Table<SessionRecord>>,
    broken: Arc<core::sync::atomic::AtomicBool>,
}

#[cfg(test)]
impl Breakable {
    fn check(&self) -> Result<(), coqui_access_kit::table::SourceError> {
        if self.broken.load(core::sync::atomic::Ordering::SeqCst) {
            Err(coqui_access_kit::table::SourceError::Unavailable(
                "the test broke the table".to_owned(),
            ))
        } else {
            Ok(())
        }
    }
}

#[cfg(test)]
impl Table<SessionRecord> for Breakable {
    fn load(
        &self,
    ) -> Result<
        coqui_access_kit::table::Snapshot<SessionRecord>,
        coqui_access_kit::table::SourceError,
    > {
        self.check()?;
        self.inner.load()
    }

    fn put(&self, record: SessionRecord) -> Result<(), coqui_access_kit::table::SourceError> {
        self.check()?;
        self.inner.put(record)
    }

    fn remove(&self, key: &str) -> Result<bool, coqui_access_kit::table::SourceError> {
        self.check()?;
        self.inner.remove(key)
    }

    fn update(
        &self,
        make: &mut coqui_access_kit::table::Update<'_, SessionRecord>,
    ) -> Result<(), coqui_access_kit::table::SourceError> {
        self.check()?;
        self.inner.update(make)
    }

    fn mutate(
        &self,
        make: &mut coqui_access_kit::table::Mutate<'_, SessionRecord>,
    ) -> Result<(), coqui_access_kit::table::SourceError> {
        self.check()?;
        self.inner.mutate(make)
    }

    fn get(
        &self,
        key: &str,
    ) -> Result<Option<SessionRecord>, coqui_access_kit::table::SourceError> {
        self.check()?;
        self.inner.get(key)
    }

    fn update_one(
        &self,
        key: &str,
        make: &mut coqui_access_kit::table::UpdateOne<'_, SessionRecord>,
    ) -> Result<(), coqui_access_kit::table::SourceError> {
        self.check()?;
        self.inner.update_one(key, make)
    }

    fn replace(&self, record: SessionRecord) -> Result<(), coqui_access_kit::table::SourceError> {
        self.check()?;
        self.inner.replace(record)
    }

    fn remove_where(
        &self,
        condition: &mut dyn FnMut(&SessionRecord) -> bool,
    ) -> Result<usize, coqui_access_kit::table::SourceError> {
        self.check()?;
        self.inner.remove_where(condition)
    }

    fn of_account(
        &self,
        account: &str,
    ) -> Result<Vec<SessionRecord>, coqui_access_kit::table::SourceError> {
        self.check()?;
        self.inner.of_account(account)
    }

    fn remove_account(&self, account: &str) -> Result<usize, coqui_access_kit::table::SourceError> {
        self.check()?;
        self.inner.remove_account(account)
    }
}

impl core::fmt::Debug for Sessions {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Sessions").finish_non_exhaustive()
    }
}

impl Sessions {
    /// Sessions in `table` that last `lifetime` (whole seconds, at least one), `limit` at once and `per_user` for one account.
    ///
    /// # Errors
    ///
    /// The shared sessions' refusal of the limits.
    pub fn new(
        table: Arc<dyn Table<SessionRecord>>,
        lifetime: Duration,
        limit: usize,
        per_user: usize,
    ) -> Result<Self, SessionError> {
        let per_user = per_user.max(1);
        let limits = SessionLimits::DEFAULT
            .lasts_s(Some(lifetime.as_secs().max(1)))
            .idle_s(None)
            .per_person(Some(u32::try_from(per_user).unwrap_or(u32::MAX)));
        #[cfg(test)]
        let broken = Arc::new(core::sync::atomic::AtomicBool::new(false));
        #[cfg(test)]
        let table: Arc<dyn Table<SessionRecord>> = Arc::new(Breakable {
            inner: table,
            broken: Arc::clone(&broken),
        });
        let kept = kit::Sessions::new(Arc::clone(&table), limits)?;
        let sessions = Self::over(kept, table, limit, per_user);
        #[cfg(test)]
        let sessions = Self { broken, ..sessions };
        Ok(sessions)
    }

    fn over(
        kept: kit::Sessions,
        table: Arc<dyn Table<SessionRecord>>,
        limit: usize,
        per_user: usize,
    ) -> Self {
        Self {
            kept: Arc::new(kept),
            table,
            limit: limit.max(1),
            per_user: per_user.max(1),
            #[cfg(test)]
            broken: Arc::new(core::sync::atomic::AtomicBool::new(false)),
        }
    }

    /// A new session for `user` with the user id `uid`, and the token the browser keeps. An account that holds its share
    /// already loses the session it has not used longest, so one account cannot fill the table. `None` when the whole table is
    /// full of live sessions of others.
    ///
    /// # Errors
    ///
    /// [`SessionError::Unavailable`] when the database cannot be read or written: nobody is signed in.
    pub fn open(
        &self,
        user: &str,
        uid: u32,
        made: Made,
    ) -> Result<Option<(String, Session)>, SessionError> {
        let person = owner_of(user, uid);
        if self.full(&person)? {
            return Ok(None);
        }
        let mut marks = Marks::default();
        if let Some(at) = made.password_at {
            marks = marks.password_at(at);
        }
        if let Some(fingerprint) = &made.fingerprint {
            marks = marks.certificate(fingerprint.as_str());
        }
        if let Some(pinned) = made.certificate_pinned {
            marks = marks.certificate_pinned(pinned);
        }
        if let Some(passkey) = &made.passkey {
            marks = marks.passkey(passkey.as_str());
        }
        if let Some(code_made) = made.code_made {
            marks = marks.code_made(code_made);
        }
        let who = SignedIn::new(person.clone(), made.done.clone())
            .name(user)
            .marks(marks);
        let issued = self.kept.issue(who)?;
        // What `per_person` ended is closed by its relays' own look at the session.
        if let Some(error) = issued.trim_error {
            tracing::warn!("older sessions of {person} could not be ended: {error}");
        }
        Ok(Some((
            issued.token,
            Session {
                user: user.to_owned(),
                uid,
                id: issued.session.id,
                password_at: made.password_at,
                fingerprint: made.fingerprint,
                certificate_pinned: made.certificate_pinned,
                done: made.done,
                code_made: made.code_made,
                passkey: made.passkey,
            },
        )))
    }

    /// Whether a new session of `person` would pass `limit`: the others' sessions, and as many of theirs as are kept beside
    /// the new one. What has run out is swept first when it would.
    fn full(&self, person: &str) -> Result<bool, SessionError> {
        let count = || -> Result<usize, SessionError> {
            let held = self
                .table
                .load()
                .map_err(|error| SessionError::Unavailable(error.to_string()))?;
            let theirs = held
                .records
                .iter()
                .filter(|record| record.account().as_deref() == Some(person))
                .count();
            let others = held.records.len() - theirs + held.unreadable.len();
            Ok(others + theirs.min(self.per_user - 1))
        };
        if count()? < self.limit {
            return Ok(false);
        }
        self.kept.sweep()?;
        Ok(count()? >= self.limit)
    }

    /// The session `token` names, when it stands.
    ///
    /// # Errors
    ///
    /// [`SessionError::Unavailable`] when the database cannot be read: the browser is neither signed in nor out.
    pub fn get(&self, token: &str) -> Result<Option<Session>, SessionError> {
        if token.is_empty() || token.len() > 256 {
            return Ok(None);
        }
        Ok(match self.kept.check(token)? {
            Checked::Stands(standing) => self.seen(&standing),
            Checked::Gone => None,
        })
    }

    /// Whether the session `id` still stands, for a relay that holds it.
    ///
    /// # Errors
    ///
    /// [`SessionError::Unavailable`] when the database cannot be read.
    pub fn alive(&self, id: &str) -> Result<bool, SessionError> {
        Ok(match self.kept.standing(id)? {
            Checked::Stands(standing) => self.seen(&standing).is_some(),
            Checked::Gone => false,
        })
    }

    /// The session `standing` is, its use written down off the request when that is due.
    fn seen(&self, standing: &StandingSession) -> Option<Session> {
        let (uid, user) = account_of(standing.person())?;
        if standing.is_due() {
            let kept = Arc::clone(&self.kept);
            let (id, person) = (standing.id().to_owned(), standing.person().to_owned());
            let spawned = thread::Builder::new()
                .name("canoa-portal-seen".to_owned())
                .spawn(move || {
                    if let Err(error) = kept.touch(&id, &person) {
                        tracing::warn!("a session's last use could not be written: {error}");
                    }
                });
            if let Err(error) = spawned {
                tracing::warn!("a session's last use could not be written: {error}");
            }
        }
        let marks = standing.marks();
        Some(Session {
            user: user.to_owned(),
            uid,
            id: standing.id().to_owned(),
            password_at: marks.password_at,
            fingerprint: marks.certificate.clone(),
            certificate_pinned: marks.certificate_pinned,
            done: standing.steps().to_vec(),
            code_made: marks.code_made,
            passkey: marks.passkey.clone(),
        })
    }

    /// Ends the session `token` names.
    ///
    /// # Errors
    ///
    /// [`SessionError::Unavailable`] when the database cannot be written: the session may stand.
    pub fn close(&self, token: &str) -> Result<(), SessionError> {
        self.kept.end(token).map(drop)
    }

    /// Ends the sessions of the account `user` with `uid` that a certificate signed in, except those of the certificate `keep`
    /// names: for when a pin is removed or replaced, so that what it let in does not outlive it.
    ///
    /// # Errors
    ///
    /// [`SessionError::Unavailable`] when the database cannot be written.
    pub fn close_certificates(
        &self,
        user: &str,
        uid: u32,
        keep: Option<&str>,
    ) -> Result<(), SessionError> {
        self.kept
            .end_all(&owner_of(user, uid), Which::Certificate { keep })
            .map(drop)
    }

    /// Ends the sessions of the account that a passkey signed in: the one named by `credential`, or every one when it is
    /// `None`. For when a passkey is removed, so that what it let in does not outlive it.
    ///
    /// # Errors
    ///
    /// [`SessionError::Unavailable`] when the database cannot be written.
    pub fn close_passkey(
        &self,
        user: &str,
        uid: u32,
        credential: Option<&str>,
    ) -> Result<(), SessionError> {
        self.kept
            .end_all(&owner_of(user, uid), Which::Passkey(credential))
            .map(drop)
    }

    /// Ends `session`, for a relay or a use that finds it no longer stands.
    ///
    /// # Errors
    ///
    /// [`SessionError::Unavailable`] when the database cannot be written.
    pub fn close_id(&self, session: &Session) -> Result<(), SessionError> {
        self.kept
            .end_id(&owner_of(&session.user, session.uid), &session.id)
            .map(drop)
    }

    /// How many sessions the table holds, run out or not.
    #[cfg(test)]
    pub fn held(&self) -> usize {
        self.table.load().map_or(0, |held| held.records.len())
    }

    /// Ends every session of the account `user` with `uid`.
    ///
    /// # Errors
    ///
    /// [`SessionError::Unavailable`] when the database cannot be written.
    pub fn close_user(&self, user: &str, uid: u32) -> Result<(), SessionError> {
        self.kept
            .end_all(&owner_of(user, uid), Which::Every)
            .map(drop)
    }
}

/// What a pending step is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Purpose {
    /// A sign-in that has passed a step and is asked for the next.
    SignIn,
    /// A signed-in person who is asked their factors again before they may set a code up; bound to that session.
    Enrol,
    /// The string `POST /portal/handoff` gives, which another browser trades once for a pending sign-in of its own; it is no
    /// cookie's, so the browser that holds the sign-in cannot be taken over by it.
    Handoff,
}

/// The word a waiting sign-in of `purpose` is kept under: a token of one purpose is nothing to another, and a setup's is bound to
/// the session that began it.
fn what(purpose: Purpose, session: Option<&str>) -> String {
    match purpose {
        Purpose::SignIn => "sign_in".to_owned(),
        Purpose::Enrol => format!("enrol/{}", session.unwrap_or_default()),
        Purpose::Handoff => "handoff".to_owned(),
    }
}

/// A sign-in, or a setup of a second factor, that has passed some steps and waits for the rest.
#[derive(Clone, Debug)]
pub struct Pending {
    /// The account the steps named, as the system spells it.
    pub user: String,
    /// Its user id: the next step must name the same one.
    pub uid: u32,
    /// What the steps are for.
    pub purpose: Purpose,
    /// For [`Purpose::Enrol`], the session that asked.
    pub session: Option<String>,
    /// The steps passed so far.
    pub done: Vec<Factor>,
    /// The tries left at the steps after the first, right or wrong.
    pub tries_left: u32,
    /// When it ends, in seconds since the epoch.
    pub ends: i64,
    /// When a password step was passed, if one was, in seconds since the epoch.
    pub password_at: Option<i64>,
    /// The fingerprint of the certificate a step carried: what a pin made from the session it opens may be.
    pub fingerprint: Option<String>,
    /// The fingerprint of the certificate the password step's request carried, if a password step passed: whether the password
    /// was typed with the session's certificate offered.
    pub password_certificate: Option<String>,
    /// The id of the passkey a step was made with, which the session it opens records.
    pub passkey: Option<String>,
    /// The waiting sign-in as the store holds it; `None` for one no step has been kept for yet.
    waiting: Option<flow::Waiting>,
}

impl Pending {
    /// Nothing passed yet, for the account `user` with `uid`.
    #[must_use]
    pub fn new(user: &str, uid: u32, purpose: Purpose, session: Option<String>) -> Self {
        Self {
            user: user.to_owned(),
            uid,
            purpose,
            session,
            done: Vec::new(),
            tries_left: 0,
            ends: 0,
            password_at: None,
            fingerprint: None,
            password_certificate: None,
            passkey: None,
            waiting: None,
        }
    }

    /// The waiting sign-in `waiting` is, kept for `purpose`; `None` when it names no account of this machine's.
    fn of(waiting: flow::Waiting, purpose: Purpose, session: Option<&str>) -> Option<Self> {
        let who = waiting.who();
        let (uid, user) = account_of(&who.person)?;
        Some(Self {
            user: user.to_owned(),
            uid,
            purpose,
            session: session.map(str::to_owned),
            done: who.steps.clone(),
            tries_left: waiting.tries_left(),
            ends: waiting.ends(),
            password_at: who.marks.password_at,
            fingerprint: who.marks.certificate.clone(),
            password_certificate: Note::of(waiting.note()).password_certificate,
            passkey: who.marks.passkey.clone(),
            waiting: Some(waiting),
        })
    }

    /// Who this is to the store: the account's owner text, its name, the steps and their marks.
    fn signed_in(&self) -> SignedIn {
        SignedIn::new(owner_of(&self.user, self.uid), self.done.clone())
            .name(&self.user)
            .marks(self.marks())
    }

    /// What the store keeps of this beside the steps and their marks.
    fn note(&self) -> Value {
        Note {
            password_certificate: self.password_certificate.clone(),
        }
        .value()
    }

    /// The marks the steps passed left.
    fn marks(&self) -> Marks {
        let mut marks = Marks::default();
        if let Some(at) = self.password_at {
            marks = marks.password_at(at);
        }
        if let Some(fingerprint) = &self.fingerprint {
            marks = marks.certificate(fingerprint.as_str());
        }
        if let Some(passkey) = &self.passkey {
            marks = marks.passkey(passkey.as_str());
        }
        marks
    }
}

/// What the portal keeps with a waiting sign-in beside its steps and marks, as the flow's note.
#[derive(Clone, Debug, Default, PartialEq, Eq, ToValue, FromValue)]
#[map(crate = ::coqui_access::guatiao)]
struct Note {
    /// The fingerprint of the certificate the password step's request carried.
    password_certificate: Option<String>,
}

impl Note {
    /// The note `value` is; nothing when it is none (a sign-in kept with no note) or another shape.
    fn of(value: &Value) -> Self {
        Self::from_value(value).unwrap_or_default()
    }

    /// This note as the flow keeps it.
    fn value(&self) -> Value {
        self.to_value().unwrap_or_else(|_| Value::null())
    }
}

/// Whether a try at a pending step may begin.
#[derive(Debug)]
pub enum Tried {
    /// The try is counted, and held until the step is judged.
    Allowed(Trying),
    /// The pending state is gone, expired, or has used up its tries: the person starts again.
    Ended,
}

/// What a step added to a sign-in came to.
#[derive(Debug)]
pub enum Settled {
    /// The steps are enough: who signed in, with every step and mark, and the certificate the password step's request carried.
    Complete(SignedIn, Option<String>),
    /// More steps are wanted: the token the browser keeps, and the sign-in as it waits.
    More(String, Pending, policy::Decision),
    /// The policy offers nothing more, or could not decide: the sign-in has ended.
    Refused,
    /// The sign-in had ended meanwhile, or the store could not keep it.
    Ended,
}

/// The policy's answer as the shared flow reads it.
pub fn shared_decision(decision: &policy::Decision) -> SignInDecision {
    SignInDecision {
        complete: decision.complete,
        methods: decision
            .offers
            .iter()
            .map(|offer| Offer {
                method: offer.method.id().to_owned(),
                providers: offer.providers.clone(),
            })
            .collect(),
        rule: decision.rule.clone(),
        ..SignInDecision::default()
    }
}

/// Whether a new waiting sign-in of `person` would pass `limit` in `table`: the others', and as many of theirs as stay beside the
/// new one when the account's oldest goes at `per_user`. What has run out is swept from `flow` first when it would, so that a
/// table full of sign-ins nobody finished takes new ones once they end. A table that cannot be read or swept is full.
fn crowded(
    flow: &Flow,
    table: &dyn Table<WaitingRecord>,
    person: &str,
    per_user: usize,
    limit: usize,
) -> bool {
    let over = || {
        table.load().map_or(true, |held| {
            let theirs = held
                .records
                .iter()
                .filter(|record| record.account().as_deref() == Some(person))
                .count();
            held.records.len() - theirs + theirs.min(per_user.saturating_sub(1)) >= limit
        })
    };
    if !over() {
        return false;
    }
    if let Err(error) = flow.sweep() {
        tracing::warn!("the waiting sign-ins that ran out could not be removed: {error}");
        return true;
    }
    over()
}

/// `span` in whole seconds, a part of one counting as one: the flow counts in seconds.
fn whole_seconds(span: Duration) -> u64 {
    span.as_secs() + u64::from(span.subsec_nanos() > 0)
}

/// Builds a flow over a table in memory, or says which limit it refuses.
fn flow_over(table: Arc<dyn Table<WaitingRecord>>, limits: FlowLimits) -> Result<Flow, String> {
    Flow::new(table, limits).map_err(|error| error.to_string())
}

/// The pending steps of browsers: the shared flow over a table held in memory only, so a restart of the portal starts everyone's
/// pending sign-in over. The browser holds the token, the table its digest.
pub struct Pendings {
    flow: Flow,
    table: Arc<dyn Table<WaitingRecord>>,
    lifetime: Duration,
    limit: usize,
    per_user: usize,
}

impl core::fmt::Debug for Pendings {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Pendings").finish_non_exhaustive()
    }
}

impl Pendings {
    /// Pending steps that last `lifetime`, allow `max_tries` tries each, `limit` at once and `per_user` for one account.
    ///
    /// # Errors
    ///
    /// The shared flow's refusal of a limit of zero.
    pub fn new(
        lifetime: Duration,
        max_tries: usize,
        limit: usize,
        per_user: usize,
    ) -> Result<Self, String> {
        let table: Arc<dyn Table<WaitingRecord>> = Arc::new(MemoryTable::default());
        let limits = FlowLimits::DEFAULT
            .lasts_s(whole_seconds(lifetime))
            .tries(u32::try_from(max_tries).unwrap_or(u32::MAX))
            .per_person(Some(u32::try_from(per_user).unwrap_or(u32::MAX)));
        Ok(Self {
            flow: flow_over(Arc::clone(&table), limits)?,
            table,
            lifetime,
            limit,
            per_user: per_user.max(1),
        })
    }

    /// Whether a new waiting sign-in of `person` would pass the limit.
    fn full(&self, person: &str) -> bool {
        crowded(
            &self.flow,
            self.table.as_ref(),
            person,
            self.per_user,
            self.limit,
        )
    }

    /// [`Pendings::open_for`] the usual lifetime.
    #[cfg(test)]
    pub fn open(&self, pending: &Pending) -> Option<String> {
        self.open_for(pending, self.lifetime)
    }

    /// Keeps `pending`, whose steps have passed, for `lifetime`, for the browser that holds the token returned. `None` when the
    /// table is full or the steps name nobody.
    pub fn open_for(&self, pending: &Pending, lifetime: Duration) -> Option<String> {
        if self.full(&owner_of(&pending.user, pending.uid)) {
            return None;
        }
        let what = what(pending.purpose, pending.session.as_deref());
        let step = self
            .flow
            .first(&what, pending.signed_in())
            .map_err(|error| tracing::warn!("a pending sign-in could not be kept: {error}"))
            .ok()?
            .lasts_s(whole_seconds(lifetime).max(1))
            .note(pending.note());
        self.flow
            .keep(step)
            .map_err(|error| tracing::warn!("a pending sign-in could not be kept: {error}"))
            .ok()
    }

    /// The pending state of `purpose` that `token` names, while it lives, also when its tries are used up; a setup's for the
    /// session `session`.
    pub fn get(&self, token: &str, purpose: Purpose, session: Option<&str>) -> Option<Pending> {
        match self.flow.find(&what(purpose, session), token) {
            Ok(Found::Waits(waiting)) => Pending::of(waiting, purpose, session),
            Ok(Found::Gone) => None,
            Err(error) => {
                tracing::warn!("a pending sign-in could not be read: {error}");
                None
            }
        }
    }

    /// Counts a try at the step `pending` waits for. A pending state that has had its tries, or is gone, is not given another:
    /// the person starts again.
    pub fn begin_try(&self, pending: &Pending) -> Tried {
        let Some(waiting) = pending.waiting.clone() else {
            return Tried::Ended;
        };
        match self.flow.begin_try(waiting) {
            Ok(flow::Tried::Held(trying)) => Tried::Allowed(trying),
            Ok(flow::Tried::Ended) => Tried::Ended,
            Err(error) => {
                tracing::warn!("a try at a pending sign-in could not be counted: {error}");
                Tried::Ended
            }
        }
    }

    /// Gives back the try `trying` holds, for a step nobody could judge.
    pub fn not_judged(&self, trying: Trying) {
        if let Err(error) = self.flow.not_judged(trying) {
            tracing::warn!("a try at a pending sign-in could not be given back: {error}");
        }
    }

    /// Keeps the step `factor` with `marks`, which `trying` was the try at, without deciding: the token, the same as before.
    /// With no try, `pending` (which holds the step) is kept anew for `lifetime`. `None` when it has ended or cannot be kept.
    pub fn keep(
        &self,
        pending: &Pending,
        trying: Option<Trying>,
        factor: Factor,
        marks: Marks,
        lifetime: Duration,
    ) -> Option<String> {
        let Some(trying) = trying else {
            return self.open_for(pending, lifetime);
        };
        let step = trying.pass(factor, marks).ok()?.note(pending.note());
        self.flow
            .keep(step)
            .map_err(|error| tracing::info!("a pending step was not kept: {error}"))
            .ok()
    }

    /// Adds the step `factor` with `marks` to the sign-in `pending` (whose try is `trying`, or none for a first step) and decides
    /// on every step passed with `decide`, again when another step came in meanwhile.
    pub fn settle(
        &self,
        pending: &Pending,
        trying: Option<Trying>,
        factor: Factor,
        marks: Marks,
        decide: &mut dyn FnMut(&[Factor]) -> Option<policy::Decision>,
    ) -> Settled {
        let stepped = match trying {
            Some(trying) => match trying.pass(factor, marks) {
                Ok(stepped) => stepped,
                Err(_) => return Settled::Refused,
            },
            // A sign-in that waits is stepped only with a try counted at it.
            None if pending.waiting.is_some() => return Settled::Ended,
            None => {
                if self.full(&owner_of(&pending.user, pending.uid)) {
                    return Settled::Ended;
                }
                let who = SignedIn::new(owner_of(&pending.user, pending.uid), vec![factor])
                    .name(&pending.user)
                    .marks(marks);
                match self.flow.first(&what(Purpose::SignIn, None), who) {
                    Ok(stepped) => stepped,
                    Err(_) => return Settled::Refused,
                }
            }
        };
        let mut stepped = stepped.note(pending.note());
        loop {
            let Some(decision) = decide(&stepped.who().steps) else {
                return Settled::Refused;
            };
            match self.flow.settle(stepped, &shared_decision(&decision)) {
                Ok(Next::Complete { who, note }) => {
                    return Settled::Complete(who, Note::of(&note).password_certificate);
                }
                Ok(Next::More { token, .. }) => {
                    return match self.get(&token, Purpose::SignIn, None) {
                        Some(state) => Settled::More(token, state, decision),
                        None => Settled::Ended,
                    };
                }
                Ok(Next::Again(again)) => stepped = again,
                Ok(Next::Refused) => return Settled::Refused,
                Ok(Next::Ended) => return Settled::Ended,
                Err(error) => {
                    tracing::warn!("a pending sign-in could not be kept: {error}");
                    return Settled::Ended;
                }
            }
        }
    }

    /// A copy of the sign-in `pending` for `purpose`, which lasts `lifetime`, with the tries it has used; the sign-in itself goes
    /// on. `None` when it has ended or the copy cannot be kept.
    pub fn copy(&self, pending: &Pending, purpose: Purpose, lifetime: Duration) -> Option<String> {
        let waiting = pending.waiting.as_ref()?;
        self.flow
            .copy(
                waiting,
                &what(purpose, None),
                Some(whole_seconds(lifetime).max(1)),
            )
            .map_err(|error| tracing::warn!("a pending sign-in could not be copied: {error}"))
            .ok()
            .flatten()
    }

    /// Trades the token of a copy kept for `from` once, whatever it comes to, for a sign-in of `to` that lasts the usual time
    /// from now. `None` when it is unknown, used or old.
    pub fn hand_over(&self, token: &str, from: Purpose, to: Purpose) -> Option<String> {
        let Ok(Found::Waits(waiting)) = self.flow.find(&what(from, None), token) else {
            return None;
        };
        self.flow
            .hand_over(waiting, &what(to, None), None)
            .map_err(|error| tracing::warn!("a pending sign-in could not be handed over: {error}"))
            .ok()
            .flatten()
    }

    /// Ends the pending state `token` names.
    pub fn close(&self, token: &str) {
        if let Err(error) = self.flow.end(token) {
            tracing::warn!("a pending sign-in could not be ended: {error}");
        }
    }

    /// Ends every pending state of the account `user` with `uid`.
    pub fn close_user(&self, user: &str, uid: u32) {
        if let Err(error) = self.flow.end_all(&owner_of(user, uid)) {
            tracing::warn!("the pending sign-ins of {user} could not be ended: {error}");
        }
    }

    /// How long a pending state lasts.
    #[must_use]
    pub const fn lifetime(&self) -> Duration {
        self.lifetime
    }
}

/// A sign-in that finished in the Office dialog and waits for the task pane to claim it.
///
/// The dialog is a window of its own, whose cookies the task pane's frame does not share, and the only thing that crosses from
/// one to the other is a string Office carries. So a sign-in that ends in the dialog opens no session there: it leaves this, and
/// the string names it. The pane's frame claims it once, and the session opens for the frame's own cookie.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Handoff {
    /// The account the steps named, as the system spells it.
    pub user: String,
    /// Its user id.
    pub uid: u32,
    /// What the session it opens is made with.
    pub made: Made,
}

/// What the store keeps under [`Handoffs`].
const OFFICE: &str = "office";

/// The sign-ins waiting to be claimed: the shared flow over a table in memory, by the digest of the string the dialog sent;
/// single use, short-lived and bounded.
pub struct Handoffs {
    flow: Flow,
    table: Arc<dyn Table<WaitingRecord>>,
    limit: usize,
    per_user: usize,
}

impl core::fmt::Debug for Handoffs {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Handoffs").finish_non_exhaustive()
    }
}

impl Handoffs {
    /// Handoffs that wait `lifetime`, `limit` at once and `per_user` for one account.
    ///
    /// # Errors
    ///
    /// The shared flow's refusal of a limit of zero.
    pub fn new(lifetime: Duration, limit: usize, per_user: usize) -> Result<Self, String> {
        let table: Arc<dyn Table<WaitingRecord>> = Arc::new(MemoryTable::default());
        let limits = FlowLimits::DEFAULT
            .lasts_s(whole_seconds(lifetime).max(1))
            .per_person(Some(u32::try_from(per_user).unwrap_or(u32::MAX)));
        Ok(Self {
            flow: flow_over(Arc::clone(&table), limits)?,
            table,
            limit,
            per_user: per_user.max(1),
        })
    }

    /// Keeps `handoff` and answers the string that claims it; the account's oldest goes when it holds its share already.
    /// `None` when the table is full.
    pub fn open(&self, handoff: Handoff) -> Option<String> {
        if crowded(
            &self.flow,
            self.table.as_ref(),
            &owner_of(&handoff.user, handoff.uid),
            self.per_user,
            self.limit,
        ) {
            return None;
        }
        let Made {
            password_at,
            fingerprint,
            certificate_pinned,
            done,
            code_made,
            passkey,
        } = handoff.made;
        let mut marks = Marks::default();
        if let Some(at) = password_at {
            marks = marks.password_at(at);
        }
        if let Some(fingerprint) = fingerprint {
            marks = marks.certificate(fingerprint);
        }
        if let Some(pinned) = certificate_pinned {
            marks = marks.certificate_pinned(pinned);
        }
        if let Some(passkey) = passkey {
            marks = marks.passkey(passkey);
        }
        if let Some(made) = code_made {
            marks = marks.code_made(made);
        }
        let who = SignedIn::new(owner_of(&handoff.user, handoff.uid), done)
            .name(&handoff.user)
            .marks(marks);
        let step = self
            .flow
            .first(OFFICE, who)
            .map_err(|error| tracing::warn!("a finished sign-in could not be kept: {error}"))
            .ok()?;
        self.flow
            .keep(step)
            .map_err(|error| tracing::warn!("a finished sign-in could not be kept: {error}"))
            .ok()
    }

    /// The handoff `token` names, taken: it is gone whether or not it was still valid, so a string is good for one claim, and of
    /// two claims at once one has it.
    pub fn take(&self, token: &str) -> Option<Handoff> {
        let found = self.flow.find(OFFICE, token);
        // Ended in any case.
        let ended = self.flow.end(token);
        let (Ok(Found::Waits(waiting)), Ok(true)) = (found, ended) else {
            return None;
        };
        let who = waiting.who();
        let (uid, user) = account_of(&who.person)?;
        Some(Handoff {
            user: user.to_owned(),
            uid,
            made: Made {
                password_at: who.marks.password_at,
                fingerprint: who.marks.certificate.clone(),
                certificate_pinned: who.marks.certificate_pinned,
                done: who.steps.clone(),
                code_made: who.marks.code_made,
                passkey: who.marks.passkey.clone(),
            },
        })
    }
}

/// A passkey challenge a browser holds, waiting for the answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ceremony {
    /// The challenge's key at the provider, which the answer is checked with.
    pub challenge: String,
    /// The account the challenge was made for, when an earlier step named one: the answer must be that account's.
    pub account: Option<(String, u32)>,
}

struct KeptCeremony {
    ceremony: Ceremony,
    until: Instant,
}

/// The passkey challenges browsers hold, by the digest of the token the browser keeps in its cookie: single use, short-lived,
/// bounded and held in memory only, so that an answer is taken only from the browser the challenge was made for.
pub struct Ceremonies {
    limit: usize,
    state: Mutex<HashMap<[u8; 32], KeptCeremony>>,
}

impl core::fmt::Debug for Ceremonies {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Ceremonies").finish_non_exhaustive()
    }
}

impl Ceremonies {
    /// A store of at most `limit` challenges waiting at once.
    #[must_use]
    pub fn new(limit: usize) -> Self {
        Self {
            limit,
            state: Mutex::new(HashMap::new()),
        }
    }

    /// Keeps `ceremony` for `lifetime` and answers the token its browser holds. The challenge the browser held before, named by
    /// `replacing`, is dropped: one browser has one at a time. `None` when the store is full of live ones of others.
    pub fn open(
        &self,
        ceremony: Ceremony,
        lifetime: Duration,
        replacing: Option<&str>,
    ) -> Option<String> {
        let token = coqui_access_kit::secret::generate("").ok()?;
        let now = Instant::now();
        let mut map = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        map.retain(|_, kept| kept.until > now);
        if let Some(old) = replacing {
            map.remove(&digest(old));
        }
        if map.len() >= self.limit {
            return None;
        }
        map.insert(
            digest(&token),
            KeptCeremony {
                ceremony,
                until: now.checked_add(lifetime)?,
            },
        );
        Some(token)
    }

    /// The challenge `token` names, taken: it is gone whether or not it was still valid, so a challenge is answered once.
    pub fn take(&self, token: &str) -> Option<Ceremony> {
        if token.is_empty() || token.len() > 128 {
            return None;
        }
        let now = Instant::now();
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        let kept = state.remove(&digest(token))?;
        (kept.until > now).then_some(kept.ceremony)
    }

    /// How many challenges wait, for a test to read.
    #[cfg(test)]
    pub(super) fn waiting(&self) -> usize {
        let now = Instant::now();
        self.state
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .values()
            .filter(|kept| kept.until > now)
            .count()
    }
}

#[cfg(test)]
mod tests {
    use super::super::signin::Method;
    use super::*;

    fn sessions(lifetime: Duration, limit: usize, per_user: usize) -> Sessions {
        Sessions::new(Arc::new(MemoryTable::default()), lifetime, limit, per_user).unwrap()
    }

    fn made(method: Method, fingerprint: Option<&str>, passkey: Option<&str>) -> Made {
        Made {
            done: vec![Factor {
                method: method.id().to_owned(),
                provider: Some("stand-in".to_owned()),
                person: Some("1".to_owned()),
            }],
            fingerprint: fingerprint.map(str::to_owned),
            passkey: passkey.map(str::to_owned),
            ..Made::default()
        }
    }

    fn open(sessions: &Sessions, user: &str, made: Made) -> String {
        sessions.open(user, 1, made).unwrap().unwrap().0
    }

    fn stands(sessions: &Sessions, token: &str) -> bool {
        sessions.get(token).unwrap().is_some()
    }

    #[test]
    fn closing_certificate_sessions_leaves_the_others_and_the_pin_that_stays() {
        let sessions = sessions(Duration::from_secs(60), 10, 10);
        let by_password = open(
            &sessions,
            "a",
            made(Method::Password, Some("sha256:new"), None),
        );
        let old = open(
            &sessions,
            "a",
            made(Method::Certificate, Some("sha256:old"), None),
        );
        let new = open(
            &sessions,
            "a",
            made(Method::Certificate, Some("sha256:new"), None),
        );
        let other = open(
            &sessions,
            "b",
            made(Method::Certificate, Some("sha256:old"), None),
        );
        sessions
            .close_certificates("a", 1, Some("sha256:new"))
            .unwrap();
        assert!(!stands(&sessions, &old));
        assert!(stands(&sessions, &new) && stands(&sessions, &by_password));
        assert!(
            stands(&sessions, &other),
            "another account's is not touched"
        );
        sessions.close_certificates("a", 1, None).unwrap();
        assert!(!stands(&sessions, &new) && stands(&sessions, &by_password));
    }

    #[test]
    fn closing_passkey_sessions_leaves_the_others_and_the_passkeys_that_stay() {
        let sessions = sessions(Duration::from_secs(60), 10, 10);
        let one = open(&sessions, "a", made(Method::Passkey, None, Some("one")));
        let two = open(&sessions, "a", made(Method::Passkey, None, Some("two")));
        let by_password = open(&sessions, "a", made(Method::Password, None, None));
        let other = open(&sessions, "b", made(Method::Passkey, None, Some("one")));
        sessions.close_passkey("a", 1, Some("one")).unwrap();
        assert!(!stands(&sessions, &one));
        assert!(stands(&sessions, &two) && stands(&sessions, &by_password));
        assert!(
            stands(&sessions, &other),
            "another account's is not touched"
        );
        sessions.close_passkey("a", 1, None).unwrap();
        assert!(!stands(&sessions, &two) && stands(&sessions, &by_password));
    }

    #[test]
    fn a_session_is_one_account_s_by_name_and_user_id_together() {
        let sessions = sessions(Duration::from_secs(60), 10, 10);
        let (token, session) = sessions
            .open("ana", 1000, Made::default())
            .unwrap()
            .unwrap();
        let (other, _) = sessions
            .open("ana", 1001, Made::default())
            .unwrap()
            .unwrap();
        assert_eq!(sessions.get(&token).unwrap(), Some(session.clone()));
        sessions.close_user("ana", 1001).unwrap();
        assert!(
            stands(&sessions, &token),
            "the name under another user id is another person"
        );
        assert!(!stands(&sessions, &other));
        sessions.close_id(&session).unwrap();
        assert!(!stands(&sessions, &token));
    }

    #[test]
    fn a_challenge_is_answered_once_by_the_browser_that_holds_its_token_and_the_store_is_bounded() {
        let ceremonies = Ceremonies::new(2);
        let made = |challenge: &str| Ceremony {
            challenge: challenge.to_owned(),
            account: None,
        };
        let life = Duration::from_secs(60);
        let first = ceremonies.open(made("one"), life, None).unwrap();
        assert!(ceremonies.take("not-a-token").is_none());
        assert_eq!(ceremonies.take(&first), Some(made("one")));
        assert!(ceremonies.take(&first).is_none(), "taken once");
        let a = ceremonies.open(made("a"), life, None).unwrap();
        let b = ceremonies.open(made("b"), life, None).unwrap();
        assert!(ceremonies.open(made("c"), life, None).is_none(), "full");
        // A browser asking again gives up the challenge it held.
        let again = ceremonies.open(made("b2"), life, Some(&b)).unwrap();
        assert!(ceremonies.take(&b).is_none());
        assert_eq!(ceremonies.take(&again), Some(made("b2")));
        assert_eq!(ceremonies.take(&a), Some(made("a")));
        let short = ceremonies
            .open(made("s"), Duration::from_millis(1), None)
            .unwrap();
        std::thread::sleep(Duration::from_millis(5));
        assert!(ceremonies.take(&short).is_none(), "expired");
        assert_eq!(ceremonies.waiting(), 0);
    }

    #[test]
    fn a_session_is_found_by_its_token_and_not_after_it_closes() {
        let sessions = sessions(Duration::from_secs(60), 4, 2);
        let (token, session) = sessions
            .open("canoatesta", 1001, Made::default())
            .unwrap()
            .unwrap();
        assert_eq!(sessions.get(&token).unwrap(), Some(session.clone()));
        assert!(sessions.alive(&session.id).unwrap());
        assert_eq!(sessions.get("not-the-token").unwrap(), None);
        let (id, _) = token.split_once('.').unwrap();
        assert_eq!(
            sessions.get(&format!("{id}.another-secret")).unwrap(),
            None,
            "the id alone opens nothing"
        );
        sessions.close(&token).unwrap();
        assert_eq!(sessions.get(&token).unwrap(), None);
        assert!(!sessions.alive(&session.id).unwrap());
    }

    #[test]
    fn a_session_ends_when_its_lifetime_does_and_the_limit_counts_only_live_ones() {
        let now = Arc::new(core::sync::atomic::AtomicI64::new(1_000_000));
        let clock = Arc::clone(&now);
        let table: Arc<dyn Table<SessionRecord>> = Arc::new(MemoryTable::default());
        let limits = SessionLimits::DEFAULT.lasts_s(Some(30)).per_person(Some(1));
        let kept = kit::Sessions::new(Arc::clone(&table), limits)
            .unwrap()
            .clock(move || clock.load(core::sync::atomic::Ordering::SeqCst));
        let sessions = Sessions::over(kept, table, 1, 1);
        let (token, _) = sessions.open("a", 1, Made::default()).unwrap().unwrap();
        assert!(sessions.open("b", 2, Made::default()).unwrap().is_none());
        now.fetch_add(31, core::sync::atomic::Ordering::SeqCst);
        assert_eq!(sessions.get(&token).unwrap(), None);
        assert!(sessions.open("b", 2, Made::default()).unwrap().is_some());
    }

    fn handoff(user: &str) -> Handoff {
        Handoff {
            user: user.to_owned(),
            uid: 1001,
            made: Made {
                done: vec![super::super::policy::factor(
                    Method::Password,
                    "stand-in",
                    1001,
                )],
                ..Made::default()
            },
        }
    }

    #[test]
    fn a_handoff_is_claimed_once_and_only_by_its_own_string() {
        let handoffs = Handoffs::new(Duration::from_secs(60), 4, 2).unwrap();
        let token = handoffs.open(handoff("a")).unwrap();
        assert!(token.len() >= 43);
        assert_eq!(handoffs.take("not-the-string"), None);
        assert_eq!(handoffs.take(&token), Some(handoff("a")));
        assert_eq!(
            handoffs.take(&token),
            None,
            "a string is good for one claim"
        );
    }

    #[test]
    fn a_handoff_ends_with_its_lifetime_and_an_account_keeps_only_its_share() {
        let short = Handoffs::new(Duration::from_secs(1), 4, 2).unwrap();
        let token = short.open(handoff("a")).unwrap();
        std::thread::sleep(Duration::from_millis(2100));
        assert_eq!(short.take(&token), None);

        let handoffs = Handoffs::new(Duration::from_secs(60), 3, 2).unwrap();
        let other = handoffs.open(handoff("b")).unwrap();
        let first = handoffs.open(handoff("a")).unwrap();
        let second = handoffs.open(handoff("a")).unwrap();
        let third = handoffs.open(handoff("a")).unwrap();
        assert!(handoffs.take(&third).is_some(), "never the new one");
        let kept = [&first, &second]
            .into_iter()
            .filter(|token| handoffs.take(token).is_some())
            .count();
        assert_eq!(kept, 1, "one of the account's went");
        assert!(
            handoffs.take(&other).is_some(),
            "another account's is not touched"
        );
    }

    /// Waits until a store whose records last one second has seen them all run out.
    fn past_a_second() {
        let start = unix_now();
        while unix_now() < start + 2 {
            std::thread::sleep(Duration::from_millis(100));
        }
    }

    #[test]
    fn a_table_of_handoffs_full_of_ones_run_out_takes_a_new_one() {
        let handoffs = Handoffs::new(Duration::from_secs(1), 2, 2).unwrap();
        handoffs.open(handoff("a")).unwrap();
        handoffs.open(handoff("b")).unwrap();
        assert!(handoffs.open(handoff("c")).is_none(), "full of live ones");
        past_a_second();
        let token = handoffs
            .open(handoff("c"))
            .expect("the ones that ran out are no longer counted");
        assert!(handoffs.take(&token).is_some());
    }

    #[test]
    fn a_table_of_waiting_sign_ins_full_of_ones_run_out_takes_a_new_one() {
        let pendings = Pendings::new(Duration::from_secs(1), 5, 2, 4).unwrap();
        pendings.open(&pending("a")).unwrap();
        pendings.open(&pending("b")).unwrap();
        assert!(pendings.open(&pending("c")).is_none(), "full of live ones");
        past_a_second();
        let token = pendings
            .open(&pending("c"))
            .expect("the ones that ran out are no longer counted");
        assert!(pendings.get(&token, Purpose::SignIn, None).is_some());
        // A first step settled is let in alike once the others have run out.
        past_a_second();
        pendings.open(&pending("d")).unwrap();
        pendings.open(&pending("f")).unwrap();
        let mut decide = |_: &[Factor]| {
            Some(super::super::policy::Decision {
                complete: false,
                offers: vec![super::super::policy::Offered {
                    method: Method::Totp,
                    providers: Vec::new(),
                }],
                rule: None,
            })
        };
        assert!(
            matches!(
                pendings.settle(
                    &Pending::new("e", 1, Purpose::SignIn, None),
                    None,
                    super::super::policy::factor(Method::Password, "stand-in", 1),
                    Marks::default(),
                    &mut decide,
                ),
                Settled::Ended
            ),
            "full of live ones"
        );
        past_a_second();
        assert!(matches!(
            pendings.settle(
                &Pending::new("e", 1, Purpose::SignIn, None),
                None,
                super::super::policy::factor(Method::Password, "stand-in", 1),
                Marks::default(),
                &mut decide,
            ),
            Settled::More(..)
        ));
    }

    #[test]
    fn two_tokens_are_never_alike() {
        let sessions = sessions(Duration::from_secs(60), 4, 4);
        let one = open(&sessions, "a", Made::default());
        let two = open(&sessions, "a", Made::default());
        assert_ne!(one, two);
        assert!(one.split_once('.').unwrap().1.len() >= 43);
    }

    #[test]
    fn an_account_that_holds_its_share_loses_a_session_and_nobody_elses() {
        let sessions = sessions(Duration::from_secs(60), 100, 2);
        let other = open(&sessions, "b", Made::default());
        let first = open(&sessions, "a", Made::default());
        let second = open(&sessions, "a", Made::default());
        let third = open(&sessions, "a", Made::default());
        let kept = [&first, &second, &third]
            .into_iter()
            .filter(|token| stands(&sessions, token))
            .count();
        assert_eq!(kept, 2, "one of the account's went");
        assert!(stands(&sessions, &third), "never the new one");
        assert!(
            stands(&sessions, &other),
            "another account's is not touched"
        );
    }

    /// A sign-in of `user` (user id 1) that has passed its password.
    fn pending(user: &str) -> Pending {
        let mut pending = Pending::new(user, 1, Purpose::SignIn, None);
        pending.done.push(super::super::policy::factor(
            Method::Password,
            "stand-in",
            1,
        ));
        pending.password_at = Some(unix_now());
        pending
    }

    #[test]
    fn a_pending_state_ends_after_its_tries_and_keeping_a_step_never_gives_a_try_back() {
        let pendings = Pendings::new(Duration::from_secs(60), 2, 10, 4).unwrap();
        let token = pendings.open(&pending("a")).unwrap();
        let stale = pendings.get(&token, Purpose::SignIn, None).unwrap();
        assert_eq!(stale.tries_left, 2);
        let Tried::Allowed(first) = pendings.begin_try(&stale) else {
            panic!("a first try");
        };
        let Tried::Allowed(_second) = pendings.begin_try(&stale) else {
            panic!("a second try");
        };
        // A step kept from the first try, read before the second began, does not undo the second.
        let code = super::super::policy::factor(Method::Totp, "stand-in", 1);
        assert_eq!(
            pendings.keep(
                &stale,
                Some(first),
                code,
                Marks::default(),
                Duration::from_secs(60)
            ),
            Some(token.clone())
        );
        let now = pendings.get(&token, Purpose::SignIn, None).unwrap();
        assert_eq!(now.tries_left, 0);
        assert_eq!(now.done.len(), 2);
        assert!(matches!(pendings.begin_try(&now), Tried::Ended));
        // Its tries used, it is still found, so that the page can say it is over and start again.
        assert!(pendings.get(&token, Purpose::SignIn, None).is_some());
        assert!(pendings.get("not-a-token", Purpose::SignIn, None).is_none());
    }

    #[test]
    fn two_right_answers_to_one_waiting_sign_in_open_it_once() {
        let pendings = Pendings::new(Duration::from_secs(60), 5, 10, 4).unwrap();
        let token = pendings.open(&pending("a")).unwrap();
        // Both requests read the waiting sign-in before either answer is decided.
        let read = || pendings.get(&token, Purpose::SignIn, None).unwrap();
        let (first, second) = (read(), read());
        let Tried::Allowed(one) = pendings.begin_try(&first) else {
            panic!("a first try");
        };
        let Tried::Allowed(two) = pendings.begin_try(&second) else {
            panic!("a second try");
        };
        let mut decide = |_: &[Factor]| {
            Some(super::super::policy::Decision {
                complete: true,
                offers: Vec::new(),
                rule: None,
            })
        };
        let settled = [(first, one), (second, two)].map(|(read, trying)| {
            let code = super::super::policy::factor(Method::Totp, "stand-in", 1);
            pendings.settle(&read, Some(trying), code, Marks::default(), &mut decide)
        });
        assert!(matches!(settled[0], Settled::Complete(..)));
        assert!(matches!(settled[1], Settled::Ended | Settled::Refused));
    }

    #[test]
    fn a_pending_state_is_one_purpose_s_and_one_session_s() {
        let pendings = Pendings::new(Duration::from_secs(60), 5, 10, 4).unwrap();
        let mut setup = pending("a");
        setup.purpose = Purpose::Enrol;
        setup.session = Some("one".to_owned());
        let token = pendings.open(&setup).unwrap();
        assert!(pendings.get(&token, Purpose::Enrol, Some("one")).is_some());
        assert!(pendings.get(&token, Purpose::Enrol, Some("two")).is_none());
        assert!(pendings.get(&token, Purpose::SignIn, None).is_none());
        // A copy for another browser is traded once for a sign-in of its own; the first goes on.
        let sign_in = pendings.open(&pending("a")).unwrap();
        let found = pendings.get(&sign_in, Purpose::SignIn, None).unwrap();
        let copy = pendings
            .copy(&found, Purpose::Handoff, Duration::from_secs(60))
            .unwrap();
        assert!(pendings.get(&copy, Purpose::SignIn, None).is_none());
        let own = pendings
            .hand_over(&copy, Purpose::Handoff, Purpose::SignIn)
            .unwrap();
        assert!(pendings.get(&own, Purpose::SignIn, None).is_some());
        assert!(
            pendings
                .hand_over(&copy, Purpose::Handoff, Purpose::SignIn)
                .is_none(),
            "once"
        );
        assert!(pendings.get(&sign_in, Purpose::SignIn, None).is_some());
    }

    #[test]
    fn a_pending_state_ends_with_its_time_and_an_account_keeps_only_its_share() {
        let short = Pendings::new(Duration::from_secs(1), 5, 10, 1).unwrap();
        let token = short.open(&pending("a")).unwrap();
        std::thread::sleep(Duration::from_millis(2100));
        assert!(short.get(&token, Purpose::SignIn, None).is_none());
        let one = Pendings::new(Duration::from_secs(60), 5, 10, 1).unwrap();
        let first = one.open(&pending("a")).unwrap();
        let other = one.open(&pending("b")).unwrap();
        let second = one.open(&pending("a")).unwrap();
        let found = |token: &str| one.get(token, Purpose::SignIn, None).is_some();
        assert!(!found(&first) && found(&second) && found(&other));
        one.close_user("a", 1);
        assert!(!found(&second) && found(&other));
        let full = Pendings::new(Duration::from_secs(60), 5, 1, 4).unwrap();
        full.open(&pending("a")).unwrap();
        assert!(full.open(&pending("b")).is_none(), "the table is full");
        // A token is long and never kept as itself.
        assert!(one.open(&pending("c")).unwrap().len() >= 43);
    }
}
