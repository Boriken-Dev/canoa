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
fn a_session_is_marked_with_the_certificate_it_was_signed_in_with_and_not_one_a_later_step_carried()
{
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

#[test]
fn a_restart_signs_nobody_out_and_what_each_session_stands_on_is_asked_again() {
    let first = rig(|_| {}, 0);
    let kept = signed_in(&first, "canoatesta");
    let remade = signed_in(&first, "canoatestb");
    let pinned = cert_login(&first, Some("MIIB-test-cert"), "198.51.100.7")
        .cookie()
        .expect("a certificate's session");
    let leaving = signed_in(&first, "canoatesta");
    for cookie in [&kept, &remade, &pinned, &leaving] {
        assert_eq!(standing(&first, cookie), 200);
    }
    first.stopper.stop();
    let second = restarted(&first);
    for cookie in [&kept, &remade, &pinned, &leaving] {
        assert_eq!(standing(&second, cookie), 200, "a restart signs nobody out");
    }
    let out = call(
        second.addr,
        "POST",
        "/portal/logout",
        &[("Cookie", leaving.clone()), ("Origin", origin(&second))],
        "",
    );
    assert_eq!(out.status, 303);
    second.stopper.stop();
    // While the portal is stopped: canoatestb is made again under another user id, and the certificate's pin is removed.
    second
        .accounts
        .accounts
        .lock()
        .unwrap()
        .insert("canoatestb".to_owned(), ("pw-b".to_owned(), mine() + 1));
    second
        .accounts
        .certificates
        .lock()
        .unwrap()
        .remove("MIIB-test-cert");
    let third = restarted(&second);
    assert_eq!(standing(&third, &kept), 200);
    assert_eq!(
        standing(&third, &remade),
        401,
        "the account is another one now"
    );
    assert_eq!(
        standing(&third, &pinned),
        401,
        "the certificate it was signed in with is no longer pinned"
    );
    assert_eq!(
        standing(&third, &leaving),
        401,
        "signed out before the restart"
    );
    // The account as it was does not bring an ended session back.
    second
        .accounts
        .accounts
        .lock()
        .unwrap()
        .insert("canoatestb".to_owned(), ("pw-b".to_owned(), mine()));
    assert_eq!(standing(&third, &remade), 401);
}

#[test]
fn a_session_kept_in_the_database_is_a_digest_and_never_the_token() {
    let rig = rig(|_| {}, 0);
    let cookie = signed_in(&rig, "canoatesta");
    let token = cookie.strip_prefix(&format!("{COOKIE}=")).unwrap();
    let (_, secret) = token.split_once('.').expect("an id and a secret");
    rig.stopper.stop();
    // The file and what SQLite has not yet moved into it from its log beside it.
    let database = &rig.inner.settings.database;
    let mut bytes = std::fs::read(database).unwrap();
    let mut log = database.clone().into_os_string();
    log.push("-wal");
    if let Ok(more) = std::fs::read(log) {
        bytes.extend(more);
    }
    let held = |needle: &str| {
        bytes
            .windows(needle.len())
            .any(|window| window == needle.as_bytes())
    };
    assert!(
        held("canoatesta"),
        "the file is the one the sessions are in"
    );
    assert!(
        !held(secret),
        "the secret a browser holds is not in the file"
    );
    assert!(!held(token));
}

#[test]
fn a_database_that_cannot_be_read_answers_503_and_signs_nobody_in_or_out() {
    let rig = rig(|_| {}, 0);
    let cookie = signed_in(&rig, "canoatesta");
    let broken = |on: bool| {
        rig.inner
            .sessions
            .broken
            .store(on, core::sync::atomic::Ordering::SeqCst);
    };
    broken(true);
    assert_eq!(standing(&rig, &cookie), 503);
    let out = call(
        rig.addr,
        "POST",
        "/portal/logout",
        &[("Cookie", cookie.clone()), ("Origin", origin(&rig))],
        "",
    );
    assert_eq!(out.status, 503);
    assert!(out.header("set-cookie").is_none(), "the cookie is kept");
    let again = login(&rig, "canoatesta", "pw-a", "198.51.100.7");
    assert_eq!(again.status, 503);
    assert!(again.cookie().is_none());
    // Back as it was: the session was never ended.
    broken(false);
    assert_eq!(standing(&rig, &cookie), 200);
}

#[test]
fn a_database_that_cannot_be_opened_stops_the_portal_at_its_start_and_names_the_file() {
    let rig = rig(|_| {}, 0);
    let mut settings = rig.inner.settings.clone();
    rig.stopper.stop();
    let folder = settings.database.with_extension("folder");
    std::fs::create_dir_all(&folder).unwrap();
    settings.database = folder.clone();
    settings.listen = Some("127.0.0.1:0".parse().unwrap());
    let Err(error) = Portal::bind(settings, rig.accounts.clone(), rig.hosts.clone()) else {
        panic!("the portal does not start");
    };
    assert!(matches!(error, PortalError::Database(_)), "{error}");
    assert!(
        error.to_string().contains(&folder.display().to_string()),
        "{error}"
    );
}
