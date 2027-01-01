//! The ways in the app is told about: `GET /portal/methods` lists them in the sign-in policy's order, and a try that is refused says
//! why in `Portal-Refusal`.

use super::sign_in_policy::{form_at, proxied};
use super::*;

const CERTIFICATE_FIRST: &str = r#"
[[sign_in_policy.config.rule]]
allow = [["certificate"], ["password"]]
"#;

const PASSWORD_FIRST: &str = r#"
[[sign_in_policy.config.rule]]
allow = [["password"], ["certificate"]]
"#;

fn methods(rig: &Rig) -> Vec<String> {
    let answer = request(
        &proxied(rig),
        "GET",
        METHODS,
        &[("X-Forwarded-For", "10.1.2.3".to_owned())],
        "",
    );
    assert_eq!(answer.status, 200, "{}", answer.body);
    let list: serde_json::Value = serde_json::from_str(&answer.body).unwrap();
    list["methods"]
        .as_array()
        .unwrap()
        .iter()
        .map(|each| each.as_str().unwrap().to_owned())
        .collect()
}

fn under(policy: &str) -> Rig {
    rig(
        |settings| settings.sign_in_policy = settings_of(policy).unwrap().sign_in_policy,
        0,
    )
}

#[test]
fn the_methods_follow_the_policys_order() {
    for (policy, first, second) in [
        (CERTIFICATE_FIRST, "certificate", "password"),
        (PASSWORD_FIRST, "password", "certificate"),
    ] {
        let rig = under(policy);
        assert_eq!(methods(&rig), [first, second]);
    }
}

#[test]
fn one_way_in_is_a_list_of_one() {
    let rig = under("[[sign_in_policy.config.rule]]\nallow = [[\"certificate\"]]\n");
    assert_eq!(methods(&rig), ["certificate"]);
}

#[test]
fn a_failed_attempt_says_why_in_a_header_and_has_no_page() {
    let rig = under(CERTIFICATE_FIRST);
    let failed = form_at(
        &rig,
        Some("10.1.2.3"),
        None,
        "method=password&user=nobody&password=wrong",
    );
    assert_eq!(failed.status, 401, "{}", failed.body);
    assert_eq!(failed.header("portal-refusal"), Some("credentials"));
    assert!(!failed.body.contains("<form") && !failed.body.contains("Sign-in failed"));
    assert!(failed.cookie().is_none());
}

#[test]
fn every_reason_a_refusal_can_give_is_in_the_documented_set() {
    use page::Notice;
    let all = [
        Notice::Failed,
        Notice::Certificate,
        Notice::NoCertificate,
        Notice::CertificateUnreadable,
        Notice::CertificateExpired,
        Notice::CertificateUnpinned,
        Notice::CertificateNoAccount,
        Notice::CertificateSeveralAccounts,
        Notice::CertificateAccountDiffers,
        Notice::Throttled,
        Notice::Busy,
        Notice::Unavailable,
        Notice::CodeFailed,
        Notice::Passkey,
        Notice::Ended,
    ];
    let mut seen: Vec<&str> = all.iter().map(|notice| notice.reason()).collect();
    seen.extend([page::ORIGIN, page::NOT_OFFERED]);
    seen.sort_unstable();
    let mut documented = page::REASONS.to_vec();
    documented.sort_unstable();
    assert_eq!(seen, documented);
    // The words are what the contract documents, written once in the portal's guide.
    let guide = include_str!("../AGENTS.md");
    for word in page::REASONS {
        assert!(
            guide.contains(&format!("`{word}`")),
            "{word} is not documented"
        );
    }
}

#[test]
fn a_portal_with_every_password_check_taken_says_it_is_busy_and_counts_nothing_against_the_address()
{
    let rig = rig(|settings| settings.max_sign_ins = 1, 0);
    // One check is under way, which is every one the portal allows.
    rig.inner
        .signing_in
        .store(1, core::sync::atomic::Ordering::SeqCst);
    let answer = cert_login(&rig, Some("MIIB-test-cert"), "203.0.113.61");
    assert_eq!(answer.status, 503, "{}", answer.body);
    assert_eq!(answer.header("portal-refusal"), Some("busy"));
    assert!(answer.cookie().is_none());
}
