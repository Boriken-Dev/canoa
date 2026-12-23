//! `GET /portal/account`: which of the portal's own pages the signed-in person may open now, and what stands in each.
//!
//! The answer is built from the decisions the pages themselves make (the sign-in policy, for the purpose `enrol`, and the
//! account's standing), so it cannot disagree with what a page then does. A page the portal does not have is left out. A page
//! that offers nothing to do now carries `allowed: false` and the `reason`.

use super::signin::FactorStanding;
use super::*;

#[derive(serde::Serialize)]
struct AccountAnswer {
    user: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    code: Option<CodePage>,
    #[serde(skip_serializing_if = "Option::is_none")]
    passkeys: Option<PasskeysPage>,
    #[serde(skip_serializing_if = "Option::is_none")]
    certificate: Option<CertificatePage>,
    sign_out: Page,
}

#[derive(serde::Serialize)]
struct Page {
    path: String,
    allowed: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    reason: Option<&'static str>,
}

impl Page {
    fn new(inner: &Inner, path: &str, reason: Option<&'static str>) -> Self {
        Self {
            path: inner.mount.path(path),
            allowed: reason.is_none(),
            reason,
        }
    }
}

#[derive(serde::Serialize)]
struct CodePage {
    set_up: bool,
    #[serde(flatten)]
    page: Page,
}

#[derive(serde::Serialize)]
struct PasskeysPage {
    count: Option<usize>,
    #[serde(flatten)]
    page: Page,
}

#[derive(serde::Serialize)]
struct CertificatePage {
    pinned: bool,
    disabled: bool,
    #[serde(flatten)]
    page: Page,
}

/// `GET /portal/account`: `401` with no session, or one that ended.
pub fn show(inner: &Inner, request: &Request, conn: &Conn) -> Response {
    let session = match authed(inner, request) {
        Ok(Some(session)) => session,
        Ok(None) => return Response::refusal(401),
        Err(refusal) => return refusal,
    };
    if let Err(refusal) = resume(inner, request, conn, &session) {
        return refusal;
    }
    let code = match factor::availability(inner, request, conn, &session) {
        Ok(available) => available.map(|(standing, reason)| CodePage {
            set_up: matches!(
                standing,
                FactorStanding::Enrolled | FactorStanding::Disabled
            ),
            page: Page::new(inner, FACTOR, reason),
        }),
        Err(refusal) => return refusal,
    };
    let passkeys = match passkeys::availability(inner, request, conn, &session) {
        Ok(available) => available.map(|held| {
            // A person who holds passkeys can always open the page to name or remove them; adding is what the policy decides.
            let reason = if held.count.is_some_and(|count| count > 0) {
                None
            } else {
                held.adding
            };
            PasskeysPage {
                count: held.count,
                page: Page::new(inner, PASSKEYS, reason),
            }
        }),
        Err(refusal) => return refusal,
    };
    let headers = if conn.from_proxy() {
        presented(request)
    } else {
        Vec::new()
    };
    let certificate = inner
        .accounts
        .certificate_status(&session.user, session.uid, &headers)
        .map(|status| {
            let reason = if status.pinned || status.presented.is_some() {
                None
            } else {
                Some(
                    "This connection carries no certificate: open the portal where the browser offers one.",
                )
            };
            CertificatePage {
                pinned: status.pinned,
                disabled: status.disabled,
                page: Page::new(inner, CERTIFICATE, reason),
            }
        });
    Response::json(
        200,
        &AccountAnswer {
            user: session.user,
            code,
            passkeys,
            certificate,
            sign_out: Page::new(inner, LOGOUT, None),
        },
    )
    .with("Cache-Control", "no-store".to_owned())
}

/// Which of the portal's own pages this portal has for the account, for the links at the foot of each.
pub(super) fn links(inner: &Inner, user: &str, uid: u32) -> page::Links {
    page::Links {
        code: inner.accounts.factor_standing(user, uid) != FactorStanding::Unsupported,
        passkeys: !matches!(
            inner.accounts.passkeys(user, uid),
            Err(signin::PasskeyError::Unsupported)
        ),
        certificate: inner.accounts.certificate_status(user, uid, &[]).is_some(),
    }
}
