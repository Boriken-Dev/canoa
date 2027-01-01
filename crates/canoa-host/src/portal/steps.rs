//! The steps of a sign-in after the first: the pending sign-in a browser holds between them, the factors it is asked for, and the
//! guards every try at one passes through.
//!
//! A first credential that the policy finds not enough opens a pending sign-in: the account it named, the steps passed and a
//! count of tries, kept in memory and named by a cookie of its own. Each try at a next step is let through the throttle under
//! the account's name and the person's own count of failures, so a code cannot be guessed by starting over or from many
//! addresses. A step must name the account the pending sign-in has; the session opens only when the policy says the steps
//! passed are enough.

use super::access::owner_of;
use super::session::{Made, Pending, Purpose, Settled, Tried, unix_now};
use super::throttle::{self, PersonTry};
use super::*;
use coqui_access::Factor;
use coqui_access_kit::flow::Trying;
use coqui_access_kit::session::Marks;
use coqui_access_kit::throttle::Limit;
use coqui_access_signin::{Enrolment, Offered};
use core::cell::Cell;
use percent_encoding::{NON_ALPHANUMERIC, utf8_percent_encode};

/// The header that names where the Office dialog goes once its sign-in is done, for a request that cannot follow a redirect.
pub const HANDOFF: &str = "Portal-Handoff";

/// The header that says a finished sign-in may go on to pin the certificate the browser offered: `certificate`.
pub const OFFER: &str = "Portal-Offer";

/// Whether the request is the app's own (a script's fetch), which cannot read where a redirect goes, and not a page's form.
fn from_app(request: &Request) -> bool {
    request
        .header("sec-fetch-mode")
        .is_some_and(|mode| mode != "navigate")
}

/// The cookie that names a browser's pending sign-in or setup.
pub const PENDING: &str = "__Host-canoa-pending";

/// Why a pending state cannot be decided now.
pub enum Stale {
    /// The account is not there any more.
    Gone,
    /// The directory or the policy could not say.
    Unavailable,
}

/// The pending state of `purpose` that the request's cookie names, also when its tries are used up.
pub fn pending_of(inner: &Inner, request: &Request, purpose: Purpose) -> Option<(String, Pending)> {
    let token = request.cookie(PENDING)?;
    let pending = inner.pendings.get(&token, purpose, None)?;
    Some((token, pending))
}

/// The setup the request's cookie names that the signed-in `session` began.
pub fn enrol_of(inner: &Inner, request: &Request, session: &Session) -> Option<(String, Pending)> {
    let token = request.cookie(PENDING)?;
    let pending = inner
        .pendings
        .get(&token, Purpose::Enrol, Some(&session.id))?;
    (pending.uid == session.uid && pending.user == session.user).then_some((token, pending))
}

/// The header that sets the pending cookie.
pub fn pending_cookie(inner: &Inner, token: &str, lifetime: Duration) -> String {
    let _ = inner;
    session_cookie(PENDING, false, token, lifetime)
}

/// The header that clears the pending cookie.
pub fn clear_pending() -> String {
    session_cookie(PENDING, false, "", Duration::ZERO)
}

/// What the policy offers for the steps a pending state has passed, and the account's groups as the directory has them now.
pub fn decide_pending(
    inner: &Inner,
    request: &Request,
    conn: &Conn,
    pending: &Pending,
    purpose: &str,
) -> Result<(policy::Decision, Vec<String>), Stale> {
    let groups = match inner.accounts.still(&pending.user, pending.uid) {
        Standing::Present(groups) => groups,
        Standing::Gone => return Err(Stale::Gone),
        _ => return Err(Stale::Unavailable),
    };
    let context = policy::context(
        purpose,
        client_address(inner, request, conn),
        Some(policy::person(&pending.user, pending.uid, &groups)),
        pending.done.clone(),
    );
    match inner.policy.decide(context) {
        Ok(mut decision) => {
            usable(inner, conn, &mut decision);
            Ok((decision, groups))
        }
        Err(why) => {
            tracing::warn!("the sign-in policy could not decide: {why}");
            Err(Stale::Unavailable)
        }
    }
}

/// A pending sign-in's next step, as the login page shows it.
pub struct Next {
    /// The cookie's token.
    pub token: String,
    /// The state now.
    pub pending: Pending,
    /// What the policy offers next.
    pub decision: policy::Decision,
    /// The account's groups.
    pub groups: Vec<String>,
}

/// The header that says whether a pending sign-in may set a one-time code up: `link` or `administrator`.
pub const SETUP: &str = "Portal-Setup";

/// `offered` with what it says of setting a code up: whether the person has one, and whether the policy lets them set one up
/// in the middle of their sign-in, asked only when they have none.
pub fn setup_offer(
    inner: &Inner,
    request: &Request,
    conn: &Conn,
    pending: &Pending,
    decision: &policy::Decision,
    offered: Offered,
) -> Offered {
    if decision.offer(Method::Totp).is_none() {
        return offered;
    }
    let enrolment = match inner.accounts.factor_standing(&pending.user, pending.uid) {
        FactorStanding::NotEnrolled => Enrolment::NotEnrolled,
        FactorStanding::Reset => Enrolment::Reset,
        FactorStanding::Enrolled | FactorStanding::Disabled => Enrolment::Enrolled,
        FactorStanding::Unknown | FactorStanding::Unsupported => Enrolment::CannotTell,
    };
    let may = matches!(enrolment, Enrolment::NotEnrolled)
        && matches!(
            decide_pending(inner, request, conn, pending, purposes::ENROL_FIRST),
            Ok((enrol, _)) if enrol.complete
        );
    offered.setup(enrolment, may)
}

/// The failure a step ends in, as the page it was made on shows it: the status, the notice and the subject of
/// the certificate that was refused.
pub type Fail<'a> = &'a dyn Fn(u16, page::Notice, Option<&str>) -> Response;

/// What a try at a step is made against.
pub struct Cx<'a> {
    pub inner: &'a Inner,
    pub request: &'a Request,
    pub conn: &'a Conn,
    pub started: Instant,
    /// The account every step must name, when an earlier step or the session already did.
    pub account: Option<(&'a str, u32)>,
    /// Its groups, for the policy.
    pub groups: &'a [String],
    /// The pending state whose tries these count against, when there is one.
    pub pending: Option<&'a (String, Pending)>,
    /// How the page shows a failure.
    pub fail: Fail<'a>,
    /// What to answer when the pending state has ended.
    pub ended: &'a dyn Fn() -> Response,
}

/// The counts a try at a step is in: the address and account's, and, once an account is named, the person's own.
pub struct Guard {
    attempt: throttle::Attempt,
    person: Option<PersonTry>,
    /// The try counted against the pending sign-in, held until the step is kept or decided; right or wrong, it stays counted.
    trying: Option<Trying>,
}

impl Guard {
    /// The step was right: its counts are taken back, all but the pending sign-in's try.
    pub fn succeeded(self, inner: &Inner) {
        inner.throttle.succeeded(self.attempt);
        if let Some(person) = self.person {
            inner.throttle.person_succeeded(person);
        }
    }

    /// The step could not be judged (every place to check it was taken): its counts are taken back, the pending sign-in's try
    /// too.
    pub fn not_judged(self, inner: &Inner) {
        inner.throttle.not_judged(self.attempt);
        if let Some(person) = self.person {
            inner.throttle.person_succeeded(person);
        }
        if let Some(trying) = self.trying {
            inner.pendings.not_judged(trying);
        }
    }

    /// The pending sign-in's try, for the step it is to be kept with.
    pub fn take_try(&mut self) -> Option<Trying> {
        self.trying.take()
    }
}

/// A step that was right.
pub struct Taken {
    pub method: Method,
    pub user: String,
    pub uid: u32,
    pub groups: Vec<String>,
    pub provider: String,
    /// The id of the passkey that signed, for a passkey step.
    pub credential: Option<String>,
    pub guard: Guard,
}

/// The answer to a step the account did not accept, counted and slowed alike whatever it failed for.
pub fn refused(cx: &Cx<'_>, notice: page::Notice) -> Response {
    after_floor(cx.inner, cx.started, (cx.fail)(401, notice, None))
}

/// What a try's failures are counted against besides the address: an account named by what was typed, or a credential that
/// names its account only once it is right.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Counted {
    /// The account whose name was typed, or the one an earlier step named.
    Account,
    /// A certificate, by the address it came from.
    Certificate,
    /// A passkey, by the address it came from.
    Passkey,
}

/// Lets a try through the guards, counting it as a failure until it proves otherwise, or answers it: the pending state has used
/// up its tries, the address and account have failed too often, or the person has.
pub fn guard_try(cx: &Cx<'_>, key: Option<&str>, counted: Counted) -> Result<Guard, Response> {
    let inner = cx.inner;
    let seen = client_address(inner, cx.request, cx.conn);
    let address = shown(seen);
    let who = match (counted, key) {
        (Counted::Certificate, _) => Some(throttle::Subject::Certificate),
        (Counted::Passkey, _) => Some(throttle::Subject::Passkey),
        (Counted::Account, Some(key)) => Some(throttle::Subject::Account(key)),
        (Counted::Account, None) => None,
    };
    let attempt = match who.map(|who| inner.throttle.begin(seen, who)) {
        Some(Ok(attempt)) => attempt,
        // Too many tries wait at once: this one was not counted, and nothing more waits for it.
        Some(Err(refused)) if refused.busy() => {
            tracing::info!("a sign-in from {address} was refused: too many tries are waiting");
            return Err((cx.fail)(503, page::Notice::Busy, None));
        }
        refused => {
            let refused = refused.and_then(Result::err);
            let limit = refused.map(|refused| refused.limit);
            tracing::info!("a sign-in from {address} was refused for its failures ({limit:?})");
            let wait = retry_after(inner, refused);
            return Err(after_floor(
                inner,
                cx.started,
                (cx.fail)(429, page::Notice::Throttled, None).with("Retry-After", wait.to_string()),
            ));
        }
    };
    // A try the throttle held off is checked by nobody and uses none of the pending sign-in's; one that finds it ended takes the
    // throttle's count back.
    let trying = match cx.pending {
        Some((token, pending)) => match inner.pendings.begin_try(pending) {
            Tried::Allowed(trying) => Some(trying),
            Tried::Ended => {
                // Over: the next request of this browser is a first step again.
                inner.pendings.close(token);
                inner.throttle.not_judged(attempt);
                tracing::info!(
                    "a pending sign-in from {address} ended: its time or its tries are used"
                );
                return Err((cx.ended)());
            }
        },
        None => None,
    };
    // An administrator's unlock, written where the portal can see it, clears what was counted for the account.
    if let Some((name, uid)) = cx.account
        && let Some(stamp) = inner.accounts.unlock_stamp(name, uid)
    {
        let mut seen = inner
            .unlocked
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if seen.get(&uid).is_none_or(|last| *last < stamp) {
            match inner.throttle.clear_person(&owner_of(name, uid)) {
                Ok(()) => {
                    seen.insert(uid, stamp);
                    tracing::info!("an administrator cleared the failure counts of {name}");
                }
                // Not marked as done: the next try asks again.
                Err(error) => {
                    tracing::warn!("the failure counts of {name} could not be cleared: {error}");
                }
            }
        }
    }
    let person = match cx.account {
        Some((name, uid)) if counted != Counted::Account || key.is_some() => {
            match inner.throttle.begin_person(&owner_of(name, uid)) {
                Ok(person) => Some(person),
                Err(refused) => {
                    let which = if refused.limit == Limit::PersonDay {
                        "in the day"
                    } else {
                        "in the window"
                    };
                    // Left counted: a refused try is a failed one for the address, which the person's count does not add to. The
                    // first in a window is logged where an administrator looks, with the account, for what it may be: someone
                    // guessing at its codes; the ones after it, which a guesser makes in numbers, are not.
                    let span = if which == "in the day" {
                        inner.settings.factor_day
                    } else {
                        inner.settings.failure_window
                    };
                    let first = {
                        let mut warned =
                            inner.warned.lock().unwrap_or_else(PoisonError::into_inner);
                        let first = warned.get(&uid).is_none_or(|at| at.elapsed() >= span);
                        if first {
                            warned.insert(uid, Instant::now());
                        }
                        first
                    };
                    if first {
                        tracing::warn!(
                            "second-step tries for {name} from {address} are refused for the account's failures {which}: its codes may be guessed at"
                        );
                    } else {
                        tracing::info!(
                            "a second-step try for {name} from {address} was refused for the account's failures {which}"
                        );
                    }
                    return Err(after_floor(
                        inner,
                        cx.started,
                        (cx.fail)(401, page::Notice::CodeFailed, None),
                    ));
                }
            }
        }
        _ => None,
    };
    if !attempt.wait.is_zero() {
        thread::sleep(attempt.wait);
    }
    Ok(Guard {
        attempt,
        person,
        trying,
    })
}

/// The seconds a refused try is told to wait (`Retry-After`): until the limit that refused it lets a try through again, in
/// whole seconds and at least one, or the whole window where that would tell of other people's tries.
fn retry_after(inner: &Inner, refused: Option<throttle::Refused>) -> u64 {
    let window = inner.settings.failure_window.as_secs().max(1);
    refused
        .and_then(|refused| refused.tell_in)
        .map_or(window, |wait| {
            let whole = wait.as_secs() + u64::from(wait.subsec_nanos() > 0);
            whole.clamp(1, window)
        })
}

/// The method a form word names.
pub fn method_of(word: Option<&str>) -> Option<Method> {
    match word {
        None | Some("password") => Some(Method::Password),
        Some(other) => Method::from_id(other),
    }
}

/// Takes one step: `method`, which the policy offered, with what the form carries. `Err` is the answer to give instead.
pub fn take_step(
    cx: &Cx<'_>,
    decision: &policy::Decision,
    method: Method,
) -> Result<Taken, Response> {
    let inner = cx.inner;
    let (request, conn) = (cx.request, cx.conn);
    let seen = client_address(inner, request, conn);
    let address = client_of(inner, request, conn);
    let Some(offer) = decision.offer(method) else {
        tracing::info!(
            "a {} sign-in from {} is not accepted (rule {})",
            method.id(),
            shown(seen),
            decision.rule_name()
        );
        return Err(Response::refused(403, page::NOT_OFFERED));
    };
    // A certificate try whose request carries no certificate is no guess: the browser chose none, and a person told to try again
    // would be locked out by their own clicks. It is not counted and no provider is asked.
    if method == Method::Certificate && !inner.accounts.carries_certificate(&presented(request)) {
        tracing::info!(
            "a certificate sign-in from {} carried no certificate",
            shown(seen)
        );
        return Err((cx.fail)(401, page::Notice::NoCertificate, None));
    }
    let providers = offer.providers.clone();
    let (user, secret, key) = match method {
        Method::Certificate => (String::new(), String::new(), None),
        // The answer is a passkey's own: it names no account, and what is counted is the address it came from.
        Method::Passkey => {
            let Some(answer) = form_field(&request.body, "answer").filter(|text| !text.is_empty())
            else {
                return Err(Response::refusal(400));
            };
            (String::new(), answer, None)
        }
        Method::Password => {
            let (Some(user), Some(password)) = (
                form_field(&request.body, "user"),
                form_field(&request.body, "password"),
            ) else {
                return Err(Response::refusal(400));
            };
            let key: String = user.trim().to_ascii_lowercase().chars().take(64).collect();
            (user, password, Some(key))
        }
        _ => {
            let (Some((name, _)), Some(code)) = (cx.account, form_field(&request.body, "code"))
            else {
                return Err(if cx.account.is_some() {
                    Response::refusal(400)
                } else {
                    Response::refused(403, page::NOT_OFFERED)
                });
            };
            let key: String = name.to_ascii_lowercase().chars().take(64).collect();
            (name.to_owned(), code.trim().to_owned(), Some(key))
        }
    };
    let refused_notice = match method {
        Method::Certificate => page::Notice::Certificate,
        Method::Password => page::Notice::Failed,
        Method::Passkey => page::Notice::Passkey,
        _ => page::Notice::CodeFailed,
    };
    let counted = match method {
        Method::Certificate => Counted::Certificate,
        Method::Passkey => Counted::Passkey,
        _ => Counted::Account,
    };
    let guard = guard_try(cx, key.as_deref(), counted)?;
    // The challenge this browser was given, taken: an answer is for one challenge, held by one browser, made for the account the
    // sign-in has (or for none, when it has none). Counted as a failure like a wrong password when there is none.
    let ceremony = if method == Method::Passkey {
        let held = request
            .cookie(passkeys::COOKIE)
            .and_then(|token| inner.ceremonies.take(&token))
            .filter(|held| {
                held.account
                    .as_ref()
                    .map(|(name, uid)| (name.as_str(), *uid))
                    == cx.account
            });
        match held {
            Some(held) => Some(held),
            None => {
                tracing::info!("a passkey sign-in from {address} had no challenge of its own");
                return Err(refused(cx, refused_notice));
            }
        }
    } else {
        None
    };
    // Only a check that reaches the operating system's accounts waits for a free place: a code is read from a file.
    let waits_in_line = !method.needs_account();
    if waits_in_line
        && inner.signing_in.fetch_add(1, Ordering::SeqCst) >= inner.settings.max_sign_ins
    {
        inner.signing_in.fetch_sub(1, Ordering::SeqCst);
        // Nothing was asked of the accounts, so nothing counts against the address.
        guard.not_judged(inner);
        return Err((cx.fail)(503, page::Notice::Busy, None));
    }
    let mut credential = None;
    let result = match method {
        Method::Certificate => {
            inner
                .accounts
                .sign_in_certificate(&presented(request), address, &providers)
        }
        Method::Passkey => {
            let challenge = ceremony.map(|held| held.challenge).unwrap_or_default();
            let answered = inner
                .accounts
                .sign_in_passkey(&secret, &challenge, address, &providers);
            credential = answered.credential;
            answered.result
        }
        Method::Password => inner.accounts.sign_in(user.trim(), &secret, &providers),
        _ => match cx.account {
            Some((name, uid)) => {
                match inner
                    .accounts
                    .check_code(name, uid, method, &secret, &providers)
                {
                    CodeCheck::Valid { provider } => SignIn::Admitted {
                        user: name.to_owned(),
                        uid,
                        groups: cx.groups.to_vec(),
                        provider,
                    },
                    CodeCheck::Refused => SignIn::Refused,
                    CodeCheck::Failed(why) => SignIn::Failed(why),
                }
            }
            None => SignIn::Refused,
        },
    };
    if waits_in_line {
        inner.signing_in.fetch_sub(1, Ordering::SeqCst);
    }
    match result {
        SignIn::Admitted {
            user,
            uid,
            groups,
            provider,
        } if !crate::portal_link::system_uid(uid) && uid >= inner.settings.min_uid => {
            if cx
                .account
                .is_some_and(|(name, expected)| name != user || expected != uid)
            {
                tracing::info!(
                    "a {} step from {address} names another account than the sign-in has",
                    method.id()
                );
                return Err(refused_try(cx, request, method, refused_notice));
            }
            Ok(Taken {
                method,
                user,
                uid,
                groups,
                provider,
                credential,
                guard,
            })
        }
        // Counted like any failed try; the log says which kind it was, and never the certificate.
        SignIn::NoCertificate => Err(certificate_failure(
            cx,
            request,
            address,
            "absent",
            page::Notice::NoCertificate,
        )),
        SignIn::Unreadable => Err(certificate_failure(
            cx,
            request,
            address,
            "unreadable",
            page::Notice::CertificateUnreadable,
        )),
        SignIn::Expired => Err(certificate_failure(
            cx,
            request,
            address,
            "expired",
            page::Notice::CertificateExpired,
        )),
        SignIn::Unpinned => Err(certificate_failure(
            cx,
            request,
            address,
            "pinned to no account",
            page::Notice::CertificateUnpinned,
        )),
        SignIn::NoAccount if method == Method::Certificate => Err(certificate_failure(
            cx,
            request,
            address,
            "trusted and names no account",
            page::Notice::CertificateNoAccount,
        )),
        SignIn::SeveralAccounts if method == Method::Certificate => Err(certificate_failure(
            cx,
            request,
            address,
            "trusted and names more than one account",
            page::Notice::CertificateSeveralAccounts,
        )),
        SignIn::AccountDiffers if method == Method::Certificate => Err(certificate_failure(
            cx,
            request,
            address,
            "trusted and its account is not the system's",
            page::Notice::CertificateAccountDiffers,
        )),
        // An account the accounts admit that the portal does not (root, or below the lowest user id) is refused as any other.
        SignIn::Admitted { .. }
        | SignIn::Refused
        | SignIn::NoAccount
        | SignIn::SeveralAccounts
        | SignIn::AccountDiffers => {
            tracing::info!("a {} sign-in from {address} failed", method.id());
            Err(refused_try(cx, request, method, refused_notice))
        }
        SignIn::Failed(why) => {
            tracing::warn!("the accounts could not be asked: {why}");
            Err(after_floor(
                inner,
                cx.started,
                (cx.fail)(503, page::Notice::Unavailable, None),
            ))
        }
    }
}

/// The answer to a certificate try that failed in a way the person can act on; the log says which, never the certificate.
fn certificate_failure(
    cx: &Cx<'_>,
    request: &Request,
    address: IpAddr,
    why: &str,
    notice: page::Notice,
) -> Response {
    tracing::info!("a certificate sign-in from {address} failed: the certificate is {why}");
    refused_certificate(cx, request, notice)
}

/// The answer to a refused certificate try, naming the certificate `request` carried when it can be read.
fn refused_certificate(cx: &Cx<'_>, request: &Request, notice: page::Notice) -> Response {
    let subject = cx
        .inner
        .accounts
        .certificate_subject(&presented(request))
        .map(|subject| {
            subject
                .chars()
                .filter(|c| !c.is_control())
                .take(page::MAX_SUBJECT)
                .collect::<String>()
        });
    after_floor(
        cx.inner,
        cx.started,
        (cx.fail)(401, notice, subject.as_deref()),
    )
}

/// The answer to a refused try with `method`, which names the certificate when that was what was tried.
fn refused_try(cx: &Cx<'_>, request: &Request, method: Method, notice: page::Notice) -> Response {
    if method == Method::Certificate {
        refused_certificate(cx, request, notice)
    } else {
        refused(cx, notice)
    }
}

/// `pending` with the step `taken` added: the steps passed, when a password was typed and the certificate its request carried, and
/// the certificate the session this opens is marked with, which is what a pin made from it may be: a certificate step's own, else
/// the one the password's request carried. Answers the step and its marks, as the store keeps them.
pub fn record_step(
    inner: &Inner,
    request: &Request,
    conn: &Conn,
    pending: &mut Pending,
    taken: &Taken,
) -> (Factor, Marks) {
    let factor = policy::factor(taken.method, &taken.provider, taken.uid);
    pending.done.retain(|done| done.method != taken.method.id());
    pending.done.push(factor.clone());
    let mut marks = Marks::default();
    let carried = || {
        if conn.from_proxy() {
            inner
                .accounts
                .certificate_status(&taken.user, taken.uid, &presented(request))
                .and_then(|status| status.presented)
                .map(|(cert, _)| cert.fingerprint)
        } else {
            None
        }
    };
    match taken.method {
        Method::Password => {
            let at = unix_now();
            pending.password_at = Some(at);
            marks = marks.password_at(at);
            pending.password_certificate = carried();
            // A certificate step's own certificate stays the session's.
            if !pending
                .done
                .iter()
                .any(|done| done.method == Method::Certificate.id())
            {
                pending
                    .fingerprint
                    .clone_from(&pending.password_certificate);
            }
        }
        Method::Passkey => {
            pending.passkey.clone_from(&taken.credential);
            if let Some(id) = &taken.credential {
                marks = marks.passkey(id.as_str());
            }
        }
        Method::Certificate => pending.fingerprint = carried(),
        _ => {}
    }
    if let Some(fingerprint) = &pending.fingerprint
        && matches!(taken.method, Method::Password | Method::Certificate)
    {
        marks = marks.certificate(fingerprint.as_str());
    }
    (factor, marks)
}

/// What a step led to.
pub enum Advance {
    /// An answer to give.
    Respond(Response),
    /// The sign-in goes on: the steps it still needs.
    Next(Box<Next>),
}

/// Decides again with the step `taken` added to `pending`: the session opens when the steps are enough, the sign-in waits for
/// more when the policy offers more, and a sign-in the policy offers nothing more is refused as a wrong password is.
pub fn advance(cx: &Cx<'_>, mut taken: Taken, pending: Option<(String, Pending)>) -> Advance {
    let inner = cx.inner;
    let (request, conn) = (cx.request, cx.conn);
    let seen = client_address(inner, request, conn);
    let address = client_of(inner, request, conn);
    let (token, mut state) = match pending {
        Some((token, state)) => (Some(token), state),
        None => (
            None,
            Pending::new(&taken.user, taken.uid, Purpose::SignIn, None),
        ),
    };
    let (factor, mut marks) = record_step(inner, request, conn, &mut state, &taken);
    // Whether the certificate is pinned by its fingerprint, asked as its step passes and not when the sign-in finishes: a pin
    // removed while another step is waited for then ends the session at its first use. Only a session so marked is asked again,
    // since a certificate a certificate authority or a pin of its key accepted is not looked up by its fingerprint.
    if taken.method == Method::Certificate
        && let Some(fingerprint) = &state.fingerprint
    {
        match inner.accounts.certificate_stands(
            &taken.user,
            taken.uid,
            &taken.provider,
            fingerprint,
        ) {
            Ok(pinned) => marks = marks.certificate_pinned(pinned),
            Err(error) => {
                tracing::warn!(
                    "the pinned certificates could not be read: the certificate step of {} is not taken ({error:?})",
                    taken.user
                );
                taken.guard.not_judged(inner);
                return Advance::Respond((cx.fail)(503, page::Notice::Unavailable, None));
            }
        }
    }
    let refused_notice = match taken.method {
        Method::Certificate => page::Notice::Certificate,
        Method::Password => page::Notice::Failed,
        Method::Passkey => page::Notice::Passkey,
        _ => page::Notice::CodeFailed,
    };
    let person = policy::person(&taken.user, taken.uid, &taken.groups);
    let undecided = Cell::new(false);
    // The steps are not enough and nothing more is asked, or the policy could not say: the sign-in ends, answered, counted and
    // slowed as a wrong password is, so nothing tells the two apart.
    let mut decide = |done: &[Factor]| match inner.policy.decide(policy::context(
        purposes::SIGN_IN,
        seen,
        Some(person.clone()),
        done.to_vec(),
    )) {
        Ok(mut decision) => {
            if !decision.complete {
                usable(inner, conn, &mut decision);
                if decision.offers.is_empty() {
                    tracing::info!(
                        "a {} sign-in from {} is not enough (rule {})",
                        taken.method.id(),
                        shown(seen),
                        decision.rule_name()
                    );
                }
            }
            Some(decision)
        }
        Err(why) => {
            tracing::warn!("the sign-in policy could not decide: {why}");
            undecided.set(true);
            None
        }
    };
    let trying = taken.guard.take_try();
    let (who, password_certificate) =
        match inner
            .pendings
            .settle(&state, trying, factor, marks, &mut decide)
        {
            Settled::Complete(who, password_certificate) => (who, password_certificate),
            Settled::More(token, pending, decision) => {
                taken.guard.succeeded(inner);
                return Advance::Next(Box::new(Next {
                    token,
                    pending,
                    decision,
                    groups: taken.groups,
                }));
            }
            Settled::Refused => {
                if undecided.get()
                    && let Some(token) = &token
                {
                    inner.pendings.close(token);
                }
                return Advance::Respond(refused(cx, refused_notice));
            }
            Settled::Ended => {
                taken.guard.succeeded(inner);
                return Advance::Respond(if token.is_some() {
                    (cx.ended)()
                } else {
                    (cx.fail)(503, page::Notice::Busy, None)
                });
            }
        };
    // Enough: the session opens with the steps it was made of, and the marks they left.
    state.done.clone_from(&who.steps);
    state.password_at = who.marks.password_at;
    state.fingerprint.clone_from(&who.marks.certificate);
    state.passkey.clone_from(&who.marks.passkey);
    // A session made with a code keeps which code it was, so that a code taken away, or set up again, does not carry it.
    let coded = state
        .done
        .iter()
        .any(|done| done.method == Method::Totp.id() || done.method == Method::RecoveryCode.id());
    let code_made = if coded {
        match inner.accounts.factor_record(&taken.user, taken.uid) {
            (FactorStanding::Unknown, _) => {
                // The time to remember cannot be read: the sign-in is not completed on a guess.
                taken.guard.succeeded(inner);
                return Advance::Respond((cx.fail)(503, page::Notice::Unavailable, None));
            }
            (_, made) => made,
        }
    } else {
        None
    };
    // The password confirms the session's certificate only when it was typed with that very certificate offered (or with none,
    // when the session has none): a pin made from the session with no second password needs that.
    let password_at = state
        .password_at
        .filter(|_| password_certificate == state.fingerprint);
    let made = Made {
        password_at,
        fingerprint: state.fingerprint.clone(),
        certificate_pinned: who.marks.certificate_pinned,
        done: state.done.clone(),
        code_made,
        passkey: state.passkey.clone(),
    };
    // A sign-in made for the Office dialog opens no session here: the dialog shares no cookies with the task pane, which is what
    // needs one. It leaves a handoff, and the string that names it goes back to the dialog's page.
    if inner.office.is_some() && request.cookie(OFFICE_COOKIE).is_some() {
        let handed = inner.handoffs.open(session::Handoff {
            user: taken.user.clone(),
            uid: taken.uid,
            made,
        });
        taken.guard.succeeded(inner);
        let Some(string) = handed else {
            return Advance::Respond((cx.fail)(503, page::Notice::Busy, None));
        };
        let ways: Vec<&str> = state.done.iter().map(|done| done.method.as_str()).collect();
        tracing::info!(
            "{} signed in from {address} by {} for the Office dialog",
            taken.user,
            ways.join(" and ")
        );
        let done = format!("{OFFICE_DONE}#done={string}");
        // A page that posted the form is sent on by the redirect; the app's own request cannot read where a redirect goes, so it is
        // told in a header, and goes there itself.
        let answer = if !from_app(request) {
            Response::redirect(&done)
        } else {
            Response::text(200, "text/plain; charset=utf-8", "")
                .with(HANDOFF, inner.mount.path(&done))
        };
        return Advance::Respond(
            answer
                .with("Set-Cookie", office::clear_marker())
                .with("Set-Cookie", clear_pending()),
        );
    }
    let opened = inner.sessions.open(&taken.user, taken.uid, made);
    let Ok(Some((session_token, _))) = opened else {
        taken.guard.succeeded(inner);
        if let Err(error) = opened {
            tracing::warn!("{} could not be signed in: {error}", taken.user);
            return Advance::Respond((cx.fail)(503, page::Notice::Unavailable, None));
        }
        return Advance::Respond((cx.fail)(503, page::Notice::Busy, None));
    };
    taken.guard.succeeded(inner);
    let ways: Vec<&str> = state.done.iter().map(|done| done.method.as_str()).collect();
    tracing::info!(
        "{} signed in from {address} by {}",
        taken.user,
        ways.join(" and ")
    );
    // A person who signed in by password with a certificate their account does not use yet is offered to pin it.
    let offered = state.password_at.is_some()
        && conn.from_proxy()
        && inner
            .accounts
            .certificate_status(&taken.user, taken.uid, &presented(request))
            .and_then(|status| status.presented)
            .is_some_and(|(cert, pin)| pin == PinState::Unpinned && !cert.expired);
    // A page that posted the form is sent on by the redirect; the app's own request cannot read where a redirect goes, so the offer is
    // a header on a `200`, and the app shows it before it goes on.
    let answer = if offered && from_app(request) {
        Response::text(200, "text/plain; charset=utf-8", "").with(OFFER, "certificate".to_owned())
    } else {
        Response::redirect(if offered { CERTIFICATE } else { "/" })
    };
    Advance::Respond(
        answer
            .with(
                "Set-Cookie",
                session_cookie(COOKIE, false, &session_token, inner.settings.session),
            )
            .with("Set-Cookie", clear_pending()),
    )
}

/// `POST /portal/login`: a step of a sign-in, the first or a next one.
pub fn sign_in(inner: &Inner, request: &Request, conn: &Conn, started: Instant) -> Response {
    if !from_own_page(request, conn) {
        return Response::refused(403, page::ORIGIN);
    }
    if !request
        .header("content-type")
        .is_some_and(|kind| kind.starts_with("application/x-www-form-urlencoded"))
    {
        return Response::refusal(400);
    }
    let word = form_field(&request.body, "method");
    if word.as_deref() == Some("cancel") {
        if let Some(token) = request.cookie(PENDING) {
            inner.pendings.close(&token);
        }
        return Response::redirect(LOGIN).with("Set-Cookie", clear_pending());
    }
    let Some(mut method) = method_of(word.as_deref()) else {
        return Response::refusal(400);
    };
    let pending = pending_of(inner, request, Purpose::SignIn);
    let fail = |status: u16, notice: page::Notice, subject: Option<&str>| {
        let answer = refusal_answer(status, notice);
        match subject {
            Some(subject) => answer.with(
                page::CERTIFICATE_SENT,
                utf8_percent_encode(subject, NON_ALPHANUMERIC).to_string(),
            ),
            None => answer,
        }
    };
    // Decided on this request's own, before the throttle counts it and before any provider is asked: a method the policy does
    // not offer from here costs the directory nothing and counts against no one.
    let (decision, groups) = match &pending {
        None => match offer_for(inner, request, conn) {
            Some(decision) => (decision, Vec::new()),
            None => return fail(503, page::Notice::Unavailable, None),
        },
        Some((token, state)) => {
            match decide_pending(inner, request, conn, state, purposes::SIGN_IN) {
                Ok((decision, groups)) if !decision.complete && !decision.offers.is_empty() => {
                    (decision, groups)
                }
                Ok(_) | Err(Stale::Gone) => {
                    inner.pendings.close(token);
                    return fail(401, page::Notice::Ended, None)
                        .with("Set-Cookie", clear_pending());
                }
                Err(Stale::Unavailable) => return fail(503, page::Notice::Unavailable, None),
            }
        }
    };
    let mut progress = (pending, decision, groups);
    let mut cookie: Option<String> = None;
    let mut immediate = false;
    loop {
        let owned = progress.0.clone();
        let (pending, decision, groups) = &progress;
        let ended = || fail(401, page::Notice::Ended, None).with("Set-Cookie", clear_pending());
        let cx = Cx {
            inner,
            request,
            conn,
            started,
            account: pending
                .as_ref()
                .map(|(_, state)| (state.user.as_str(), state.uid)),
            groups,
            pending: pending.as_ref(),
            fail: &fail,
            ended: &ended,
        };
        let taken = match take_step(&cx, decision, method) {
            Ok(taken) => taken,
            Err(response) => {
                return match &cookie {
                    Some(cookie) => response.with("Set-Cookie", cookie.clone()),
                    None => response,
                };
            }
        };
        match advance(&cx, taken, owned) {
            Advance::Respond(response) => return response,
            Advance::Next(next) => {
                let set = pending_cookie(inner, &next.token, inner.pendings.lifetime());
                // The browser that sent a password with a certificate that is pinned to this account is not asked to click for it. A
                // certificate that is not this account's is no guess to count against the person, so it is not tried: they are
                // asked, and choose.
                if !immediate
                    && method != Method::Certificate
                    && conn.from_proxy()
                    && next.decision.offer(Method::Certificate).is_some()
                    && inner.accounts.carries_certificate(&presented(request))
                    && inner
                        .accounts
                        .certificate_status(
                            &next.pending.user,
                            next.pending.uid,
                            &presented(request),
                        )
                        .and_then(|status| status.presented)
                        .is_some_and(|(cert, pin)| pin == PinState::Yours && !cert.expired)
                {
                    immediate = true;
                    method = Method::Certificate;
                    cookie = Some(set);
                    progress = (Some((next.token, next.pending)), next.decision, next.groups);
                    continue;
                }
                return Response::redirect(LOGIN).with("Set-Cookie", set);
            }
        }
    }
}
