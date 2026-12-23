//! What a session stands on: the account that signed in, by its name and user id together, and the credential it was signed in
//! with. Each is checked at every use, and a session that has lost one ends.

use super::sign_in_policy::{flow_rig_apart, form_holding, set_to};
use super::*;

/// What `GET /portal/session` answers the browser holding `cookie`.
fn standing(rig: &Rig<impl Sized>, cookie: &str) -> u16 {
    call(
        rig.addr,
        "GET",
        "/portal/session",
        &[("Cookie", cookie.to_owned())],
        "",
    )
    .status
}

#[test]
fn a_session_ends_when_its_account_is_made_again_under_the_same_name_with_another_user_id() {
    let rig = rig(|_| {}, 0);
    let cookie = signed_in(&rig, "canoatesta");
    assert_eq!(standing(&rig, &cookie), 200);
    rig.accounts
        .accounts
        .lock()
        .unwrap()
        .insert("canoatesta".to_owned(), ("pw-a".to_owned(), mine() + 1));
    assert_eq!(standing(&rig, &cookie), 401);
    // Ended, not paused: the account as it was does not bring it back.
    rig.accounts
        .accounts
        .lock()
        .unwrap()
        .insert("canoatesta".to_owned(), ("pw-a".to_owned(), mine()));
    assert_eq!(standing(&rig, &cookie), 401);
}

#[test]
fn a_session_ends_when_its_user_id_is_another_accounts_now() {
    let rig = rig(|_| {}, 0);
    let cookie = signed_in(&rig, "canoatesta");
    assert_eq!(standing(&rig, &cookie), 200);
    {
        let mut accounts = rig.accounts.accounts.lock().unwrap();
        let held = accounts.remove("canoatesta").unwrap();
        accounts.insert("ana".to_owned(), held);
    }
    assert_eq!(standing(&rig, &cookie), 401);
    rig.accounts
        .accounts
        .lock()
        .unwrap()
        .insert("canoatesta".to_owned(), ("pw-a".to_owned(), mine()));
    assert_eq!(standing(&rig, &cookie), 401);
}

#[test]
fn a_waiting_sign_in_never_passes_with_a_step_that_names_another_person() {
    let rig = flow_rig_apart(
        &serde_json::json!({"rule": [{"allow": [["password", "certificate"]]}]}),
        |_| {},
    );
    let first = form_holding(
        &rig,
        Some("10.1.2.3"),
        None,
        None,
        "method=password&user=alice&password=pw",
    );
    let pending = format!(
        "{}={}",
        steps::PENDING,
        set_to(&first, steps::PENDING).expect("the sign-in waits")
    );
    // Bob's certificate is right, and his: it is no step of alice's sign-in.
    let other = form_holding(
        &rig,
        Some("10.1.2.3"),
        Some("bob"),
        Some(&pending),
        "method=certificate",
    );
    assert_eq!(other.status, 401, "{}", other.body);
    assert!(set_to(&other, COOKIE).is_none(), "no session");
    let own = form_holding(
        &rig,
        Some("10.1.2.3"),
        Some("alice"),
        Some(&pending),
        "method=certificate",
    );
    let session = set_to(&own, COOKIE).expect("alice's own certificate completes it");
    let answer = call(
        rig.addr,
        "GET",
        "/portal/session",
        &[("Cookie", format!("{COOKIE}={session}"))],
        "",
    );
    assert_eq!(answer.status, 200);
    assert!(answer.body.contains("\"alice\""), "{}", answer.body);
}

/// A certificate step first, then the password from a request that carries another certificate.
const CERTIFICATE_THEN_PASSWORD: &str = r#"
[[sign_in_policy.config.rule]]
allow = [["certificate", "password"]]
"#;

#[test]
fn a_session_is_marked_with_the_certificate_it_was_signed_in_with_and_not_one_a_later_step_carried() {
    let rig = rig(
        |settings| {
            settings.sign_in_policy = settings_of(CERTIFICATE_THEN_PASSWORD)
                .unwrap()
                .sign_in_policy;
        },
        0,
    );
    let first = form_holding(
        &rig,
        Some("198.51.100.7"),
        Some("MIIB-test-cert"),
        None,
        "method=certificate",
    );
    let pending = format!(
        "{}={}",
        steps::PENDING,
        set_to(&first, steps::PENDING).expect("the sign-in waits for the password")
    );
    let second = form_holding(
        &rig,
        Some("198.51.100.7"),
        Some("MIIB-renewed"),
        Some(&pending),
        "method=password&user=canoatesta&password=pw-a",
    );
    let session = format!(
        "{COOKIE}={}",
        set_to(&second, COOKIE).expect("both steps passed")
    );
    assert_eq!(standing(&rig, &session), 200);
    // The certificate the password's request carried replaces the pin of the one that signed this session in.
    let pinned = cert_page(
        &rig,
        "POST",
        &session,
        Some("MIIB-renewed"),
        "action=enrol&password=pw-a",
    );
    assert_eq!(pinned.status, 200, "{}", pinned.body);
    assert!(
        rig.accounts
            .certificates
            .lock()
            .unwrap()
            .contains_key("MIIB-renewed")
    );
    assert_eq!(
        standing(&rig, &session),
        401,
        "the certificate this session was signed in with is no longer pinned"
    );
}
