//! The second step of a sign-in through the portal's own request handling: the pending sign-in between steps, its time and tries,
//! the counts that bound guessing a code, setting a code up (who may, and that nobody else can) and taking it away.
//!
//! The first half runs stand-in accounts that count each time they are asked. The second runs the real one-time code provider,
//! built beside the tests, over a file, with codes computed from the secret an authenticator app would be given.

use std::sync::OnceLock;

use std::path::Path;

use hmac::{Hmac, KeyInit, Mac as _};

use super::sign_in_policy::{
    Flow, flow_rig_apart, form_holding, index_at, methods_holding, proxied, set_to,
};
use super::*;

/// The sign-in a code follows: a password and then a code.
fn two_steps() -> serde_json::Value {
    serde_json::json!({"rule": [{"allow": [["password", "totp"], ["password", "recovery_code"]]}]})
}

fn two_step_rig(change: impl FnOnce(&mut Settings)) -> Rig<Flow> {
    flow_rig_apart(&two_steps(), change)
}

/// What `GET /portal/methods` says in `Portal-Setup` for the sign-in the cookie holds.
fn setup_said(rig: &Rig<impl Sized>, cookie: &str) -> Option<String> {
    let answer = request(
        &proxied(rig),
        "GET",
        METHODS,
        &[("Cookie", cookie.to_owned())],
        "",
    );
    assert_eq!(answer.status, 200, "{}", answer.body);
    answer.header(steps::SETUP).map(str::to_owned)
}

fn cookie_of(token: &str) -> String {
    format!("{}={token}", steps::PENDING)
}

/// A sign-in at its password step: the pending cookie the browser now holds.
fn first_step(rig: &Rig<Flow>, from: &str) -> String {
    let answer = form_holding(
        rig,
        Some(from),
        None,
        None,
        "method=password&user=alice&password=pw",
    );
    assert_eq!(answer.status, 303, "{}", answer.body);
    assert_eq!(answer.header("location"), Some(LOGIN));
    assert!(
        set_to(&answer, COOKIE).is_none(),
        "no session after a first step that is not enough"
    );
    cookie_of(&set_to(&answer, steps::PENDING).expect("a pending cookie"))
}

fn code_at(rig: &Rig<Flow>, from: &str, pending: &str, code: &str) -> Answer {
    form_holding(
        rig,
        Some(from),
        None,
        Some(pending),
        &format!("method=totp&code={code}"),
    )
}

fn calls(rig: &Rig<Flow>) -> usize {
    rig.accounts.asked.lock().unwrap().len()
}

#[test]
fn a_sign_in_that_waits_too_long_ends_and_the_right_code_is_then_not_asked() {
    let rig = two_step_rig(|settings| settings.pending = Duration::from_secs(1));
    let pending = first_step(&rig, "10.1.2.3");
    assert_eq!(
        methods_holding(&rig, Some("10.1.2.3"), Some(&pending))
            .0
            .as_deref(),
        Some("next")
    );
    // The store counts whole seconds.
    thread::sleep(Duration::from_millis(2100));
    let before = calls(&rig);
    let late = code_at(&rig, "10.1.2.3", &pending, "123456");
    assert_eq!(
        late.status, 403,
        "the code is not offered to a sign-in that is gone"
    );
    assert!(late.cookie().is_none());
    assert_eq!(calls(&rig), before, "nobody was asked");
    assert_eq!(
        methods_holding(&rig, Some("10.1.2.3"), Some(&pending)).0,
        None,
        "the browser is back at the first step"
    );
}

#[test]
fn a_sign_in_allows_so_many_tries_then_ends_without_asking_about_the_next_even_if_it_is_right() {
    let rig = two_step_rig(|settings| {
        settings.max_pending_tries = 2;
        settings.max_factor_failures_per_person = 100;
    });
    let pending = first_step(&rig, "10.1.2.3");
    for _ in 0..2 {
        let wrong = code_at(&rig, "10.1.2.3", &pending, "000000");
        assert_eq!(wrong.status, 401);
        assert_eq!(wrong.header("portal-refusal"), Some("code-wrong"));
    }
    let before = calls(&rig);
    let third = code_at(&rig, "10.1.2.3", &pending, "123456");
    assert_eq!(third.status, 401);
    assert_eq!(
        third.header("portal-refusal"),
        Some("sign-in-ended"),
        "the app is told to start again"
    );
    assert!(third.cookie().is_none(), "no session");
    assert_eq!(calls(&rig), before, "the right code was never checked");
    // The cookie names nothing now, and the cleared cookie is sent.
    assert!(
        third
            .headers
            .iter()
            .any(|(name, value)| name.eq_ignore_ascii_case("set-cookie")
                && value.starts_with(&format!("{}=;", steps::PENDING)))
    );
    assert_eq!(
        code_at(&rig, "10.1.2.3", &pending, "123456").status,
        403,
        "a code with no sign-in waiting is not offered"
    );
}

#[test]
fn starting_over_does_not_give_back_the_guesses_a_person_has_failed() {
    let rig = two_step_rig(|settings| {
        settings.max_pending_tries = 2;
        settings.max_factor_failures_per_person = 3;
    });
    let first = first_step(&rig, "10.1.2.3");
    for _ in 0..2 {
        assert_eq!(code_at(&rig, "10.1.2.3", &first, "000000").status, 401);
    }
    // A new sign-in, as the page's "start over" makes: its pending state has all its tries, the person has one failure left.
    let second = first_step(&rig, "10.1.2.3");
    assert_eq!(code_at(&rig, "10.1.2.3", &second, "000000").status, 401);
    let before = calls(&rig);
    let right = code_at(&rig, "10.1.2.3", &second, "123456");
    assert_eq!(right.status, 401, "three failures stop the fourth try");
    assert!(right.cookie().is_none());
    assert_eq!(calls(&rig), before, "and the code is not checked");
}

#[test]
fn a_person_who_is_guessed_at_from_many_addresses_is_refused_whichever_address_asks() {
    let rig = two_step_rig(|settings| settings.max_factor_failures_per_person = 3);
    for index in 0..3 {
        let from = format!("10.1.2.{index}");
        let pending = first_step(&rig, &from);
        assert_eq!(code_at(&rig, &from, &pending, "000000").status, 401);
    }
    // An address that has failed nothing, with the password and then the right code.
    let pending = first_step(&rig, "10.1.2.200");
    let before = calls(&rig);
    let right = code_at(&rig, "10.1.2.200", &pending, "123456");
    assert_eq!(right.status, 401);
    assert!(right.cookie().is_none());
    assert_eq!(
        calls(&rig),
        before,
        "the third party's authenticator was not asked"
    );
    assert_eq!(
        rig.inner
            .throttle
            .failures_from("10.1.2.200".parse().unwrap()),
        1,
        "the refused try counts against the address that made it"
    );
}

#[test]
fn a_persons_failures_are_forgotten_when_the_window_passes() {
    let rig = two_step_rig(|settings| {
        settings.max_factor_failures_per_person = 2;
        settings.failure_window = Duration::from_secs(60);
    });
    let pending = first_step(&rig, "10.1.2.3");
    for _ in 0..2 {
        assert_eq!(code_at(&rig, "10.1.2.3", &pending, "000000").status, 401);
    }
    assert_eq!(code_at(&rig, "10.1.2.3", &pending, "123456").status, 401);
    rig.inner.throttle.pass(60);
    let answer = code_at(&rig, "10.1.2.3", &pending, "123456");
    assert_eq!(answer.status, 303, "{}", answer.body);
    assert!(set_to(&answer, COOKIE).is_some());
}

#[test]
fn the_address_and_account_pair_stops_guessing_with_a_too_many_failures_answer() {
    let rig = two_step_rig(|settings| {
        settings.max_failures_per_pair = 2;
        settings.max_factor_failures_per_person = 100;
    });
    let pending = first_step(&rig, "10.1.2.3");
    for _ in 0..2 {
        let wrong = code_at(&rig, "10.1.2.3", &pending, "000000");
        assert_eq!(wrong.status, 401);
        assert_eq!(wrong.header("portal-refusal"), Some("code-wrong"));
    }
    let before = calls(&rig);
    let stopped = code_at(&rig, "10.1.2.3", &pending, "123456");
    assert_eq!(stopped.status, 429);
    assert!(stopped.header("retry-after").is_some());
    assert_eq!(calls(&rig), before);
}

#[test]
fn a_pending_sign_in_belongs_to_the_browser_that_began_it() {
    let rig = two_step_rig(|_| {});
    let mine_cookie = first_step(&rig, "10.1.2.3");
    let before = calls(&rig);
    // Another browser, from the same address, with the right code and no cookie.
    let other = form_holding(
        &rig,
        Some("10.1.2.3"),
        None,
        None,
        "method=totp&code=123456",
    );
    assert_eq!(other.status, 403);
    // A cookie that is made up names nothing.
    let made_up = code_at(
        &rig,
        "10.1.2.3",
        &cookie_of("A".repeat(43).as_str()),
        "123456",
    );
    assert_eq!(made_up.status, 403);
    assert_eq!(calls(&rig), before);
    // The first step cannot be passed again while the pending sign-in only offers a code.
    let again = form_holding(
        &rig,
        Some("10.1.2.3"),
        None,
        Some(&mine_cookie),
        "method=password&user=alice&password=pw",
    );
    assert_eq!(again.status, 403);
    assert_eq!(calls(&rig), before);
}

#[test]
fn starting_over_ends_the_pending_sign_in() {
    let rig = two_step_rig(|_| {});
    let pending = first_step(&rig, "10.1.2.3");
    assert_eq!(
        methods_holding(&rig, Some("10.1.2.3"), Some(&pending)).0,
        Some("next".to_owned())
    );
    let cancelled = form_holding(
        &rig,
        Some("10.1.2.3"),
        None,
        Some(&pending),
        "method=cancel",
    );
    assert_eq!(cancelled.status, 303);
    assert_eq!(cancelled.header("location"), Some(LOGIN));
    assert_eq!(code_at(&rig, "10.1.2.3", &pending, "123456").status, 403);
    assert_eq!(
        methods_holding(&rig, Some("10.1.2.3"), Some(&pending)).0,
        None
    );
}

#[test]
fn the_methods_of_the_next_step_are_the_ones_the_policy_offers_and_not_the_first_again() {
    let rig = flow_rig_apart(
        &serde_json::json!({"rule": [{"allow": [
            ["password", "totp"], ["password", "recovery_code"], ["password", "certificate"]
        ]}]}),
        |_| {},
    );
    let pending = first_step(&rig, "10.1.2.3");
    let (step, methods) = methods_holding(&rig, Some("10.1.2.3"), Some(&pending));
    assert_eq!(step.as_deref(), Some("next"));
    // The code is the first step offered; the first step is not asked again.
    assert_eq!(methods, ["totp", "recovery_code", "certificate"]);
    let answer = request(
        &proxied(&rig),
        "GET",
        METHODS,
        &[
            ("X-Forwarded-For", "10.1.2.3".to_owned()),
            ("Cookie", pending),
        ],
        "",
    );
    assert!(
        answer
            .header("cache-control")
            .is_some_and(|value| value.contains("no-store"))
    );
}

#[test]
fn a_certificate_that_comes_with_the_password_is_tried_at_once_only_when_it_is_pinned_to_the_account()
 {
    let rig = flow_rig_apart(
        &serde_json::json!({"rule": [{"allow": [["password", "certificate"]]}]}),
        |_| {},
    );
    let same = form_holding(
        &rig,
        Some("10.1.2.3"),
        Some("alice"),
        None,
        "method=password&user=alice&password=pw",
    );
    assert_eq!((same.status, same.header("location")), (303, Some("/")));
    assert!(set_to(&same, COOKIE).is_some(), "one request, a session");
    // A certificate that is another person's, or no one's, is not tried: it would be a failure counted against a person who only
    // sent a password, and they are asked for the step instead.
    for carried in ["bob", "stranger"] {
        let before = calls(&rig);
        let counted_before = rig
            .inner
            .throttle
            .failures_from("10.1.2.3".parse().unwrap());
        let other = form_holding(
            &rig,
            Some("10.1.2.3"),
            Some(carried),
            None,
            "method=password&user=alice&password=pw",
        );
        assert_eq!(
            (other.status, other.header("location")),
            (303, Some(LOGIN)),
            "{carried}"
        );
        assert!(set_to(&other, COOKIE).is_none());
        assert!(
            set_to(&other, steps::PENDING).is_some(),
            "the sign-in goes on"
        );
        assert_eq!(
            calls(&rig),
            before + 1,
            "{carried}: only the password was asked"
        );
        assert_eq!(
            rig.inner
                .throttle
                .failures_from("10.1.2.3".parse().unwrap()),
            counted_before,
            "{carried}: nothing counted"
        );
    }
    let other = form_holding(
        &rig,
        Some("10.1.2.3"),
        Some("bob"),
        None,
        "method=password&user=alice&password=pw",
    );
    let pending = cookie_of(&set_to(&other, steps::PENDING).expect("the sign-in goes on"));
    // Tried as the step, another person's is refused by name.
    let refused = form_holding(
        &rig,
        Some("10.1.2.3"),
        Some("bob"),
        Some(&pending),
        "method=certificate",
    );
    assert_eq!(refused.status, 401);
    assert_eq!(refused.header("portal-certificate"), Some("CN%3Dbob"));
    let finished = form_holding(
        &rig,
        Some("10.1.2.3"),
        Some("alice"),
        Some(&pending),
        "method=certificate",
    );
    assert_eq!(finished.status, 303);
    assert!(set_to(&finished, COOKIE).is_some());
}

#[test]
fn a_session_that_a_code_opened_stands_at_resume_and_a_pending_sign_in_is_no_session() {
    let rig = two_step_rig(|_| {});
    let pending = first_step(&rig, "10.1.2.3");
    // Nothing behind the sign-in is given on a pending cookie.
    assert_eq!(
        request(
            &proxied(&rig),
            "GET",
            web::HOST_INDEX,
            &[("Cookie", pending.clone())],
            ""
        )
        .status,
        401
    );
    let done = code_at(&rig, "10.1.2.3", &pending, "123456");
    let session = format!("{COOKIE}={}", set_to(&done, COOKIE).unwrap());
    assert_eq!(index_at(&rig, &session, Some("10.1.2.3")).status, 200);
    // The pending cookie was cleared with the session.
    assert!(done.headers.iter().any(|(name, value)| {
        name.eq_ignore_ascii_case("set-cookie")
            && value.starts_with(&format!("{}=;", steps::PENDING))
    }));
}

// ---- the real one-time code provider ----

pub(super) use crate::portal::test_plugin::plugin;

pub(super) fn file_source(path: &Path) -> serde_json::Value {
    serde_json::json!({"source": {"file": {"path": path, "format": "toml"}}})
}

pub(super) fn real_entry(provider: &str, config: &serde_json::Value) -> Entry {
    let mut entry = Entry::new(provider);
    entry.library = Some(plugin(provider));
    entry.config = crate::portal::tests::map_of(config);
    entry
}

/// The name of the account this test process runs as, which is the one the stand-in hosts run.
pub(super) fn my_name() -> String {
    use coqui_access::Directory as _;
    use coqui_access::Lookup;
    let system = coqui_access_system::SystemAccounts::builder()
        .account_check(coqui_access_system::AccountCheck::Off)
        .min_uid(0)
        .build()
        .unwrap();
    system
        .lookup(Lookup {
            by: "id".to_owned(),
            value: mine().to_string(),
            ..Lookup::default()
        })
        .unwrap()
        .expect("this process's user is in the directory")
        .name
}

/// The code an authenticator app shows `ahead` thirty-second steps from now, for the secret in a setup link.
pub(super) fn code_in(link: &str, ahead: i64) -> String {
    let secret = link
        .split(['?', '&'])
        .find_map(|part| part.strip_prefix("secret="))
        .unwrap();
    let key = data_encoding::BASE32_NOPAD
        .decode(secret.as_bytes())
        .unwrap();
    let now = i64::try_from(
        SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .unwrap()
            .as_secs(),
    )
    .unwrap();
    let mut mac = <Hmac<sha1::Sha1> as KeyInit>::new_from_slice(&key).unwrap();
    mac.update(&u64::try_from(now / 30 + ahead).unwrap().to_be_bytes());
    let digest = mac.finalize().into_bytes();
    let offset = usize::from(digest[19] & 0x0f);
    let number = u32::from_be_bytes([
        digest[offset] & 0x7f,
        digest[offset + 1],
        digest[offset + 2],
        digest[offset + 3],
    ]);
    format!("{:06}", number % 1_000_000)
}

/// A file of the password provider holding `password` for `name`, put through the provider's own account kind, in `dir`.
pub(super) fn password_file(dir: &Path, name: &str) -> PathBuf {
    let passwords = dir.join("passwords.toml");
    {
        use coqui_access::guatiao::library::Registry;
        use coqui_access::{AccountPut, Accounts as AccountKind};
        let mut registry = Registry::new("seed", "0");
        registry.set_import_search(coqui_access::guatiao::library::ImportSearch::Library);
        registry
            .load_file(&plugin("coqui_access_password"))
            .unwrap();
        let config = access_value(&file_source(&passwords));
        let accounts: Arc<dyn AccountKind> = Arc::new(
            registry
                .offer::<dyn AccountKind>("coqui_access_password")
                .unwrap()
                .unwrap()
                .instantiate(&config)
                .unwrap(),
        );
        accounts
            .put(AccountPut {
                name: name.to_owned(),
                secret: Some(PASSWORD.to_owned()),
                ..AccountPut::default()
            })
            .unwrap();
    }
    passwords
}

/// The portal over the real password file and one-time code providers, for the account this process runs as.
struct Real {
    rig: Rig<Access>,
    name: String,
    dir: PathBuf,
}

impl Drop for Real {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

pub(super) const PASSWORD: &str = "correct horse";

fn real(rules: &serde_json::Value, change: impl FnOnce(&mut Settings)) -> Real {
    real_hosted(rules, change, None)
}

/// [`real`] with real hosts in place of the stand-ins, when it gives them.
fn real_hosted(
    rules: &serde_json::Value,
    change: impl FnOnce(&mut Settings),
    hosts: Option<RealHosts>,
) -> Real {
    static COUNT: AtomicUsize = AtomicUsize::new(0);
    let dir = crate::test_isolation::temp_dir().join(format!(
        "canoa-second-{}-{}",
        std::process::id(),
        COUNT.fetch_add(1, Ordering::SeqCst)
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let name = my_name();
    let passwords = password_file(&dir, &name);
    let mut totp = file_source(&dir.join("totp.toml"));
    totp["skew"] = 10.into();
    totp["issuer"] = "Canoa Test".into();
    let own = Settings {
        min_uid: mine().max(1),
        account_check: crate::portal::settings::AccountCheckMode::Off,
        authenticators: vec![
            real_entry("coqui_access_password", &file_source(&passwords)),
            real_entry("coqui_access_totp", &totp),
        ],
        libraries_any_owner: true,
        ..Settings::default()
    };
    let access = Arc::new(Access::new(&own).unwrap());
    let rules = crate::portal::tests::map_of(rules);
    let rig = rig_hosted(
        access,
        |settings| {
            settings.sign_in_policy = Some(Entry {
                provider: policy::RULES.to_owned(),
                library: None,
                config: rules,
                enrol: false,
            });
            change(settings);
        },
        0,
        None,
        hosts,
    );
    Real { rig, name, dir }
}

pub(super) fn access_value(value: &serde_json::Value) -> coqui_access::guatiao::Value {
    coqui_access::guatiao::Value::from(crate::portal::tests::map_of(value))
}

impl Real {
    fn password_body(&self) -> String {
        format!("method=password&user={}&password={PASSWORD}", self.name)
    }

    fn form(&self, from: &str, cookies: &[&str], body: &str) -> Answer {
        let to = proxied(&self.rig);
        let mut extra = vec![
            ("Origin", to.origin()),
            (
                "Content-Type",
                "application/x-www-form-urlencoded".to_owned(),
            ),
            ("X-Forwarded-For", from.to_owned()),
        ];
        if !cookies.is_empty() {
            extra.push(("Cookie", cookies.join("; ")));
        }
        request(&to, "POST", LOGIN, &extra, body)
    }

    fn factor(&self, from: &str, cookies: &[&str], body: &str) -> Answer {
        let to = proxied(&self.rig);
        let mut extra = vec![
            ("Origin", to.origin()),
            (
                "Content-Type",
                "application/x-www-form-urlencoded".to_owned(),
            ),
            ("X-Forwarded-For", from.to_owned()),
        ];
        if !cookies.is_empty() {
            extra.push(("Cookie", cookies.join("; ")));
        }
        request(&to, "POST", FACTOR, &extra, body)
    }

    fn factor_page(&self, from: &str, cookies: &[&str]) -> Answer {
        let mut extra = vec![("X-Forwarded-For", from.to_owned())];
        if !cookies.is_empty() {
            extra.push(("Cookie", cookies.join("; ")));
        }
        request(&proxied(&self.rig), "GET", FACTOR, &extra, "")
    }

    /// A password sign-in; the cookie it sets and whether it is a session.
    fn password_step(&self, from: &str) -> Answer {
        self.form(from, &[], &self.password_body())
    }

    fn uid(&self) -> u32 {
        mine()
    }
}

fn session_cookie(answer: &Answer) -> String {
    format!("{COOKIE}={}", set_to(answer, COOKIE).expect("a session"))
}

fn pending_cookie_of(answer: &Answer) -> String {
    cookie_of(&set_to(answer, steps::PENDING).expect("a pending sign-in"))
}

/// The `otpauth://` link a setup page shows.
fn link_in(page: &str) -> String {
    let start = page.find("otpauth://").expect("a setup link on the page");
    let end = page[start..].find('<').unwrap() + start;
    page[start..end].replace("&amp;", "&")
}

/// The recovery codes a setup page shows.
fn recovery_codes_in(page: &str) -> Vec<String> {
    page.split("<li>")
        .skip(1)
        .map(|part| part.split("</li>").next().unwrap().to_owned())
        .collect()
}

/// A rule set where a code follows the password, and a person with only the password may set a code up.
fn first_use_may_set_up() -> serde_json::Value {
    serde_json::json!({"rule": [
        {"purposes": ["enrol_first"], "allow": [["password"]]},
        {"allow": [["password", "totp"], ["password", "recovery_code"]]},
    ]})
}

#[test]
fn a_person_with_no_code_is_asked_to_set_one_up_and_signs_in_with_the_code_they_confirm() {
    let real = real(&first_use_may_set_up(), |_| {});
    let first = real.password_step("10.1.2.3");
    assert_eq!(first.status, 303);
    let pending = pending_cookie_of(&first);
    // The page of the pending sign-in offers to set one up, and nothing is waiting yet.
    assert_eq!(setup_said(&real.rig, &pending).as_deref(), Some("link"));
    assert_eq!(
        real.rig.accounts.factor_standing(&real.name, real.uid()),
        FactorStanding::NotEnrolled
    );
    // Begin: the link as text and as a drawing with no script, and the recovery codes once.
    let begun = real.factor("10.1.2.3", &[&pending], "action=begin");
    assert_eq!(begun.status, 200, "{}", begun.body);
    assert!(begun.body.contains("<svg class=\"qr\""));
    assert!(!begun.body.contains("<script"));
    assert!(
        begun
            .header("cache-control")
            .is_some_and(|value| value.contains("no-store"))
    );
    let link = link_in(&begun.body);
    assert_eq!(recovery_codes_in(&begun.body).len(), 10);
    // Still not a factor, and a wrong code does not make it one.
    assert_eq!(
        real.rig.accounts.factor_standing(&real.name, real.uid()),
        FactorStanding::NotEnrolled
    );
    let wrong = real.factor("10.1.2.3", &[&pending], "action=confirm&code=000000");
    assert_eq!(wrong.status, 401);
    assert_eq!(
        real.rig.accounts.factor_standing(&real.name, real.uid()),
        FactorStanding::NotEnrolled
    );
    // The first code from the app confirms it, and that is the step the sign-in waited for.
    let done = real.factor(
        "10.1.2.3",
        &[&pending],
        &format!("action=confirm&code={}", code_in(&link, 0)),
    );
    assert_eq!(
        (done.status, done.header("location")),
        (303, Some("/")),
        "{}",
        done.body
    );
    let session = session_cookie(&done);
    assert_eq!(index_at(&real.rig, &session, Some("10.1.2.3")).status, 200);
    assert_eq!(
        real.rig.accounts.factor_standing(&real.name, real.uid()),
        FactorStanding::Enrolled
    );
    // The next sign-in asks for the code, and the code from the app works.
    let again = real.password_step("10.1.2.3");
    let pending = pending_cookie_of(&again);
    assert_eq!(setup_said(&real.rig, &pending), None);
    let signed = real.form(
        "10.1.2.3",
        &[&pending],
        &format!("method=totp&code={}", code_in(&link, 1)),
    );
    assert_eq!(signed.status, 303, "{}", signed.body);
    assert_eq!(
        index_at(&real.rig, &session_cookie(&signed), Some("10.1.2.3")).status,
        200
    );
}

#[test]
fn an_administrator_resets_a_code_and_the_next_sign_in_sets_one_up_again_while_a_session_that_used_it_ends()
 {
    let real = real(&first_use_may_set_up(), |_| {});
    let pending = pending_cookie_of(&real.password_step("10.1.2.3"));
    let begun = real.factor("10.1.2.3", &[&pending], "action=begin");
    let link = link_in(&begun.body);
    let session = session_cookie(&real.factor(
        "10.1.2.3",
        &[&pending],
        &format!("action=confirm&code={}", code_in(&link, 0)),
    ));
    assert_eq!(index_at(&real.rig, &session, Some("10.1.2.3")).status, 200);
    // The administrator's reset, as `canoa portal factor reset` does it.
    assert_eq!(
        real.rig.accounts.reset_factor(&real.name, real.uid()),
        Ok(true)
    );
    assert_eq!(
        real.rig.accounts.reset_factor(&real.name, real.uid()),
        Ok(false)
    );
    assert_eq!(
        index_at(&real.rig, &session, Some("10.1.2.3")).status,
        401,
        "a session made with the code does not outlive it"
    );
    // The account is the administrator's now: a password does not set a code up again, even where a rule lets a first one be.
    assert_eq!(
        real.rig.accounts.factor_standing(&real.name, real.uid()),
        FactorStanding::Reset
    );
    // The recovery codes went with it.
    let pending = pending_cookie_of(&real.password_step("10.1.2.3"));
    assert_eq!(
        setup_said(&real.rig, &pending).as_deref(),
        Some("administrator")
    );
    for body in ["action=begin", "action=confirm&code=123456"] {
        let answer = real.factor("10.1.2.3", &[&pending], body);
        assert_eq!(answer.status, 403, "{body}");
        assert!(!answer.body.contains("otpauth://"));
    }
    assert_eq!(
        real.rig.accounts.factor_standing(&real.name, real.uid()),
        FactorStanding::Reset,
        "nothing was begun"
    );
    let recovery = recovery_codes_in(&begun.body).remove(0);
    assert_eq!(
        real.form(
            "10.1.2.3",
            &[&pending],
            &format!("method=recovery_code&code={recovery}")
        )
        .status,
        401
    );
}

#[test]
fn with_no_enrol_rule_nobody_sets_a_code_up_for_themselves_and_nothing_is_begun() {
    let real = real(
        &serde_json::json!({"rule": [{"allow": [["password", "totp"]]}]}),
        |_| {},
    );
    let pending = pending_cookie_of(&real.password_step("10.1.2.3"));
    assert_eq!(
        setup_said(&real.rig, &pending).as_deref(),
        Some("administrator")
    );
    for body in [
        "action=begin",
        "action=confirm&code=123456",
        "action=step&method=password",
    ] {
        let answer = real.factor("10.1.2.3", &[&pending], body);
        assert!(answer.status == 403, "{body}: {}", answer.status);
        assert!(!answer.body.contains("otpauth://"));
    }
    let shown = real.factor_page("10.1.2.3", &[&pending]);
    assert!(
        shown.body.contains("administrator")
            && !shown.body.contains("name=\"action\" value=\"begin\"")
    );
    assert_eq!(
        real.rig.accounts.factor_standing(&real.name, real.uid()),
        FactorStanding::NotEnrolled
    );
    assert!(
        !real.dir.join("totp.toml.pending").exists()
            || std::fs::read_to_string(real.dir.join("totp.toml.pending"))
                .unwrap()
                .trim()
                .is_empty(),
        "no setup was begun"
    );
}

#[test]
fn setting_a_code_up_needs_an_account_a_cookie_and_the_page_it_was_sent_from() {
    let real = real(&first_use_may_set_up(), |_| {});
    // No cookie at all.
    for body in [
        "action=begin",
        "action=confirm&code=123456",
        "action=step&method=password",
    ] {
        assert_eq!(real.factor("10.1.2.3", &[], body).status, 401, "{body}");
    }
    assert_eq!(real.factor_page("10.1.2.3", &[]).status, 303);
    // A cookie that names nothing.
    let nothing = cookie_of(&"B".repeat(43));
    assert_eq!(
        real.factor("10.1.2.3", &[&nothing], "action=begin").status,
        401
    );
    // A pending sign-in's cookie begins a setup only from the site's own page.
    let pending = pending_cookie_of(&real.password_step("10.1.2.3"));
    let to = proxied(&real.rig);
    let cross = request(
        &to,
        "POST",
        FACTOR,
        &[
            (
                "Content-Type",
                "application/x-www-form-urlencoded".to_owned(),
            ),
            ("Cookie", pending.clone()),
            ("X-Forwarded-For", "10.1.2.3".to_owned()),
        ],
        "action=begin",
    );
    assert_eq!(cross.status, 403);
    let foreign = request(
        &to,
        "POST",
        FACTOR,
        &[
            ("Origin", "http://elsewhere.example".to_owned()),
            (
                "Content-Type",
                "application/x-www-form-urlencoded".to_owned(),
            ),
            ("Cookie", pending),
            ("X-Forwarded-For", "10.1.2.3".to_owned()),
        ],
        "action=begin",
    );
    assert_eq!(foreign.status, 403);
    assert_eq!(
        real.rig.accounts.factor_standing(&real.name, real.uid()),
        FactorStanding::NotEnrolled
    );
}

#[test]
fn a_person_with_a_code_cannot_replace_it_while_signing_in_with_the_password_alone() {
    let real = real(&first_use_may_set_up(), |_| {});
    let pending = pending_cookie_of(&real.password_step("10.1.2.3"));
    let link = link_in(&real.factor("10.1.2.3", &[&pending], "action=begin").body);
    real.factor(
        "10.1.2.3",
        &[&pending],
        &format!("action=confirm&code={}", code_in(&link, 0)),
    );
    assert_eq!(
        real.rig.accounts.factor_standing(&real.name, real.uid()),
        FactorStanding::Enrolled
    );
    // An attacker with the password reaches the second step and asks to set a code up instead of giving one.
    let pending = pending_cookie_of(&real.password_step("203.0.113.9"));
    let attempt = real.factor("203.0.113.9", &[&pending], "action=begin");
    assert_eq!(attempt.status, 403);
    assert!(!attempt.body.contains("otpauth://"));
    let confirm = real.factor("203.0.113.9", &[&pending], "action=confirm&code=123456");
    assert_eq!(confirm.status, 403);
    // The real code still works afterwards.
    let signed = real.form(
        "10.1.2.3",
        &[&pending],
        &format!("method=totp&code={}", code_in(&link, 1)),
    );
    assert_eq!(signed.status, 303);
}

#[test]
fn a_signed_in_person_shows_the_factors_the_enrol_rule_asks_again_before_they_may_set_a_code_up() {
    // Signed in by password; setting a code up needs the password typed again.
    let real = real(
        &serde_json::json!({"rule": [
            {"purposes": ["enrol"], "allow": [["password"]]},
            {"allow": [["password"]]},
        ]}),
        |_| {},
    );
    let session = session_cookie(&real.password_step("10.1.2.3"));
    let page = real.factor_page("10.1.2.3", &[&session]);
    assert_eq!(page.status, 200);
    assert!(
        page.body.contains("show who you are again") && page.body.contains("name=\"password\"")
    );
    // The cookie alone begins nothing.
    let refused = real.factor("10.1.2.3", &[&session], "action=begin");
    assert_eq!(refused.status, 403);
    assert!(!refused.body.contains("otpauth://"));
    assert_eq!(
        real.factor("10.1.2.3", &[&session], "action=confirm&code=123456")
            .status,
        403
    );
    // A wrong password is a failed try and shows nothing.
    let wrong = real.factor(
        "10.1.2.3",
        &[&session],
        &format!(
            "action=step&method=password&user={}&password=wrong",
            real.name
        ),
    );
    assert_eq!(wrong.status, 401);
    assert!(set_to(&wrong, steps::PENDING).is_none());
    assert_eq!(
        real.factor("10.1.2.3", &[&session], "action=begin").status,
        403
    );
    // The right one opens the setup, for a short time, to that session alone.
    let shown = real.factor(
        "10.1.2.3",
        &[&session],
        &format!(
            "action=step&method=password&user={}&password={PASSWORD}",
            real.name
        ),
    );
    assert_eq!(shown.status, 200, "{}", shown.body);
    let enrol = pending_cookie_of(&shown);
    assert!(shown.body.contains("value=\"begin\""));
    let begun = real.factor("10.1.2.3", &[&session, &enrol], "action=begin");
    assert_eq!(begun.status, 200);
    let link = link_in(&begun.body);
    // Another session of the same person did not show the password: the enrol cookie is theirs alone.
    let other = session_cookie(&real.password_step("10.1.2.4"));
    assert_eq!(
        real.factor("10.1.2.4", &[&other, &enrol], "action=begin")
            .status,
        403
    );
    let done = real.factor(
        "10.1.2.3",
        &[&session, &enrol],
        &format!("action=confirm&code={}", code_in(&link, 0)),
    );
    assert_eq!(done.status, 200, "{}", done.body);
    assert!(done.body.contains("Your code is set up"));
    assert_eq!(
        real.rig.accounts.factor_standing(&real.name, real.uid()),
        FactorStanding::Enrolled
    );
    // It was one use: the setup is closed again.
    assert_eq!(
        real.factor("10.1.2.3", &[&session, &enrol], "action=begin")
            .status,
        403
    );
}

#[test]
fn a_code_that_belongs_to_another_account_is_not_accepted_for_this_one() {
    let real = real(&first_use_may_set_up(), |_| {});
    // Someone else has a code set up: their account is another user id.
    let other = mine() + 1;
    let begun = real
        .rig
        .accounts
        .begin_factor("someone", other, false)
        .unwrap();
    real.rig
        .accounts
        .confirm_factor("someone", other, &code_in(&begun.uri, 0))
        .unwrap();
    assert_eq!(
        real.rig.accounts.factor_standing("someone", other),
        FactorStanding::Enrolled
    );
    // This account has none; its sign-in is given the other's valid code.
    let pending = pending_cookie_of(&real.password_step("10.1.2.3"));
    let answer = real.form(
        "10.1.2.3",
        &[&pending],
        &format!("method=totp&code={}", code_in(&begun.uri, 1)),
    );
    assert_eq!(answer.status, 401, "{}", answer.body);
    assert!(set_to(&answer, COOKIE).is_none());
    // Nor a recovery code of theirs.
    let recovery = real.form(
        "10.1.2.3",
        &[&pending],
        &format!("method=recovery_code&code={}", begun.codes[0]),
    );
    assert_eq!(recovery.status, 401);
}

#[test]
fn wrong_codes_to_the_real_provider_stop_a_guesser_who_changes_address_and_the_right_code_then_fails()
 {
    let real = real(&first_use_may_set_up(), |settings| {
        settings.max_factor_failures_per_person = 3;
    });
    let pending = pending_cookie_of(&real.password_step("10.1.2.3"));
    let link = link_in(&real.factor("10.1.2.3", &[&pending], "action=begin").body);
    real.factor(
        "10.1.2.3",
        &[&pending],
        &format!("action=confirm&code={}", code_in(&link, 0)),
    );
    for index in 0..3 {
        let from = format!("10.9.9.{index}");
        let pending = pending_cookie_of(&real.password_step(&from));
        let wrong = real.form(&from, &[&pending], "method=totp&code=000000");
        assert_eq!(wrong.status, 401);
    }
    let from = "10.8.8.8";
    let pending = pending_cookie_of(&real.password_step(from));
    let right = real.form(
        from,
        &[&pending],
        &format!("method=totp&code={}", code_in(&link, 1)),
    );
    assert_eq!(
        right.status, 401,
        "three failures from other addresses stop this one"
    );
    assert!(set_to(&right, COOKIE).is_none());
}

// ---- nothing secret is written down ----

static LOG: OnceLock<Mutex<Vec<u8>>> = OnceLock::new();

#[derive(Clone, Copy)]
struct Capture;

impl Write for Capture {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        LOG.get_or_init(Mutex::default)
            .lock()
            .unwrap()
            .extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl<'a> tracing_subscriber::fmt::MakeWriter<'a> for Capture {
    type Writer = Self;

    fn make_writer(&'a self) -> Self::Writer {
        *self
    }
}

#[test]
fn neither_the_seed_nor_a_code_nor_the_password_is_written_to_the_log_or_an_error_page() {
    let installed = capture_installed();
    let real = real(&first_use_may_set_up(), |settings| {
        settings.max_failures_per_pair = 100;
        settings.max_failures_per_address = 1000;
    });
    let mut pages = String::new();
    let first = real.password_step("10.1.2.3");
    let pending = pending_cookie_of(&first);
    let begun = real.factor("10.1.2.3", &[&pending], "action=begin");
    let link = link_in(&begun.body);
    let secret = link
        .split(['?', '&'])
        .find_map(|part| part.strip_prefix("secret="))
        .unwrap()
        .to_owned();
    let recovery = recovery_codes_in(&begun.body);
    let wrong_confirm = real.factor("10.1.2.3", &[&pending], "action=confirm&code=135790");
    pages.push_str(&wrong_confirm.body);
    let done = real.factor(
        "10.1.2.3",
        &[&pending],
        &format!("action=confirm&code={}", code_in(&link, 0)),
    );
    // Failures of every kind with codes that are recognisable.
    let pending = pending_cookie_of(&real.password_step("10.1.2.3"));
    for body in [
        "method=totp&code=246801",
        "method=recovery_code&code=ZZZZZ-ZZZZZ",
        "method=password&user=nobody&password=hunter2-unique",
    ] {
        pages.push_str(&real.form("10.1.2.3", &[&pending], body).body);
    }
    let signed = real.form(
        "10.1.2.3",
        &[&pending],
        &format!("method=totp&code={}", code_in(&link, 2)),
    );
    assert_eq!(signed.status, 303);
    let used = recovery[0].clone();
    let pending = pending_cookie_of(&real.password_step("10.1.2.3"));
    let by_recovery = real.form(
        "10.1.2.3",
        &[&pending],
        &format!("method=recovery_code&code={used}"),
    );
    assert_eq!(by_recovery.status, 303);
    assert_eq!(done.status, 303);
    thread::sleep(Duration::from_millis(100));
    let log =
        String::from_utf8_lossy(&LOG.get_or_init(Mutex::default).lock().unwrap()).into_owned();
    if installed {
        assert!(log.contains("signed in"), "the log was captured");
        for secret_text in [
            secret.as_str(),
            link.as_str(),
            PASSWORD,
            "246801",
            "135790",
            "ZZZZZ-ZZZZZ",
            "hunter2-unique",
            used.as_str(),
            recovery[1].as_str(),
            code_in(&link, 1).as_str(),
            code_in(&link, 2).as_str(),
        ] {
            assert!(
                !log.contains(secret_text),
                "the log holds a secret: {secret_text}"
            );
        }
    }
    for secret_text in [
        secret.as_str(),
        "246801",
        "135790",
        "ZZZZZ-ZZZZZ",
        "hunter2-unique",
        PASSWORD,
    ] {
        assert!(
            !pages.contains(secret_text),
            "an error page echoes {secret_text}"
        );
    }
}

#[test]
fn a_setup_link_and_codes_are_only_in_the_one_answer_that_makes_them() {
    let real = real(&first_use_may_set_up(), |_| {});
    let pending = pending_cookie_of(&real.password_step("10.1.2.3"));
    let begun = real.factor("10.1.2.3", &[&pending], "action=begin");
    let link = link_in(&begun.body);
    let first_code = recovery_codes_in(&begun.body).remove(0);
    for answer in [
        real.factor_page("10.1.2.3", &[&pending]),
        request(
            &proxied(&real.rig),
            "GET",
            LOGIN,
            &[("Cookie", pending.clone())],
            "",
        ),
        request(
            &proxied(&real.rig),
            "GET",
            METHODS,
            &[("Cookie", pending.clone())],
            "",
        ),
    ] {
        assert!(!answer.body.contains(&link) && !answer.body.contains(&first_code));
    }
}

/// What the app does of a pending sign-in on a desktop: asks for an address (`POST /portal/handoff`) and has the system's browser
/// open it.
fn handoff_post(real: &Real, cookies: &[&str], origin: bool) -> Answer {
    let to = proxied(&real.rig);
    let mut extra = vec![("X-Forwarded-For", "10.1.2.3".to_owned())];
    if origin {
        extra.push(("Origin", to.origin()));
    }
    if !cookies.is_empty() {
        extra.push(("Cookie", cookies.join("; ")));
    }
    request(&to, "POST", HANDOFF_PATH, &extra, "")
}

#[test]
fn a_pending_sign_in_is_carried_once_to_another_browser_that_then_sets_a_code_up() {
    let real = real(&first_use_may_set_up(), |_| {});
    let pending = pending_cookie_of(&real.password_step("10.1.2.3"));
    // Nothing is carried without the pending cookie, or from a page that is not the portal's own.
    assert_eq!(handoff_post(&real, &[], true).status, 401);
    assert_eq!(handoff_post(&real, &[&pending], false).status, 403);
    let carried = handoff_post(&real, &[&pending], true);
    assert_eq!(carried.status, 200, "{}", carried.body);
    let to = carried
        .header(steps::HANDOFF)
        .expect("an address")
        .to_owned();
    assert!(to.starts_with("/portal/factor?handoff="), "{to}");
    // The other browser holds no cookie: the string is all it has. It is sent on to the page with a pending sign-in of its own.
    let there = request(
        &proxied(&real.rig),
        "GET",
        &to,
        &[("X-Forwarded-For", "10.1.2.3".to_owned())],
        "",
    );
    assert_eq!(
        (there.status, there.header("location")),
        (303, Some(FACTOR))
    );
    let other = pending_cookie_of(&there);
    assert_ne!(other, pending, "a pending sign-in of its own");
    assert_eq!(setup_said(&real.rig, &other).as_deref(), Some("link"));
    // The string is good once.
    let again = request(
        &proxied(&real.rig),
        "GET",
        &to,
        &[("X-Forwarded-For", "10.1.2.3".to_owned())],
        "",
    );
    assert_eq!((again.status, again.header("location")), (303, Some(LOGIN)));
    assert!(again.header("set-cookie").is_none());
    // The page begins a setup for that browser, and the app's own pending sign-in goes on: the code it confirms is the one the
    // person types there.
    let begun = real.factor("10.1.2.3", &[&other], "action=begin");
    assert_eq!(begun.status, 200, "{}", begun.body);
    let link = link_in(&begun.body);
    assert_eq!(setup_said(&real.rig, &pending).as_deref(), Some("link"));
    let signed = real.form(
        "10.1.2.3",
        &[&pending],
        &format!("method=totp&code={}", code_in(&link, 0)),
    );
    assert_eq!(
        signed.status, 401,
        "a code is no step until it is confirmed"
    );
    // A string the portal never made, or one that is the pending cookie's own, carries nothing.
    for string in ["nothing", pending.split('=').nth(1).unwrap()] {
        let none = request(
            &proxied(&real.rig),
            "GET",
            &format!("{FACTOR}?handoff={string}"),
            &[("X-Forwarded-For", "10.1.2.3".to_owned())],
            "",
        );
        assert_eq!((none.status, none.header("location")), (303, Some(LOGIN)));
    }
}

/// Serves the portal over the real password and one-time code providers on a loopback port, for the browser runs in
/// `clients/browser/chromium/e2e/`, until the file named by `CANOA_TEST_SERVE_UNTIL` exists. `CANOA_TEST_SITE` names the folder of
/// the built web app the portal serves (the sign-in the browser shows is the app's); without it there is no site.
/// `CANOA_TEST_SERVE_UNTIL=/tmp/stop CANOA_TEST_SITE=<dir> cargo test -p canoa-host --features portal --lib serve_for_a_browser -- --ignored --nocapture`.
#[test]
#[ignore = "serves until a file exists, for a browser run"]
fn serve_for_a_browser() {
    let until =
        PathBuf::from(std::env::var("CANOA_TEST_SERVE_UNTIL").expect("the file that ends the run"));
    let site = std::env::var_os("CANOA_TEST_SITE").map(PathBuf::from);
    let real = real(&first_use_may_set_up(), |settings| {
        settings.max_failures_per_pair = 50;
        settings.max_failures_per_address = 500;
        settings.session = Duration::from_secs(600);
        settings.site = site;
    });
    println!(
        "{}",
        serde_json::json!({
            "serving": {
                "url": format!("http://localhost:{}", real.rig.addr.port()),
                "user": real.name,
                "password": PASSWORD,
            }
        })
    );
    while !until.exists() {
        thread::sleep(Duration::from_millis(200));
    }
}

/// [`serve_for_a_browser`] for the desktop app's run (`app/integration_test/portal_sign_in_test.dart`), which needs no built web app
/// (the portal serves a placeholder page) and signs in with a password. Two portals: `url` has a password alone as the way in and
/// real hosts, a `canoa serve --portal` for the person with the scripted agent as its one entry (`CANOA_TEST_HOST_PROGRAM` names a
/// built `canoa` and `CANOA_TEST_HOST_AGENT` a built `stdio_agent`), so a key is proved to a host and a session on it answers;
/// `setup.url` asks a code after the password, which a person who has none may set up.
/// `CANOA_TEST_SERVE_UNTIL=/tmp/stop CANOA_TEST_HOST_PROGRAM=target/debug/canoa CANOA_TEST_HOST_AGENT=target/debug/examples/stdio_agent cargo test -p canoa-host --features portal --lib serve_for_a_desktop -- --ignored --nocapture`.
#[test]
#[ignore = "serves until a file exists, for a desktop app run"]
fn serve_for_a_desktop() {
    let until =
        PathBuf::from(std::env::var("CANOA_TEST_SERVE_UNTIL").expect("the file that ends the run"));
    let program = PathBuf::from(std::env::var("CANOA_TEST_HOST_PROGRAM").expect("a built canoa"));
    let agent = PathBuf::from(std::env::var("CANOA_TEST_HOST_AGENT").expect("a built stdio_agent"));
    let loosen = |settings: &mut Settings| {
        settings.max_failures_per_pair = 50;
        settings.max_failures_per_address = 500;
        settings.session = Duration::from_secs(600);
    };
    let hosted = real_hosted(
        &serde_json::json!({"rule": [{"allow": [["password"]]}]}),
        loosen,
        Some(RealHosts::new(program, agent)),
    );
    let setup = real(&first_use_may_set_up(), loosen);
    println!(
        "{}",
        serde_json::json!({
            "serving": {
                "url": format!("http://localhost:{}", hosted.rig.addr.port()),
                "user": hosted.name,
                "password": PASSWORD,
                "setup": {"url": format!("http://localhost:{}", setup.rig.addr.port()), "user": setup.name},
            }
        })
    );
    while !until.exists() {
        thread::sleep(Duration::from_millis(200));
    }
}

// ---- setting a code up inside a sign-in is its own purpose ----

/// A policy where a signed-in person may set a code up with their password, and a sign-in may not.
fn enrol_but_not_first() -> serde_json::Value {
    serde_json::json!({"rule": [
        {"purposes": ["enrol"], "allow": [["password"]]},
        {"allow": [["password", "totp"], ["password", "recovery_code"]]},
    ]})
}

#[test]
fn a_rule_for_enrol_does_not_let_a_sign_in_set_a_code_up() {
    let real = real(&enrol_but_not_first(), |_| {});
    // Whoever holds the password is at the second step of an account that has no code.
    let pending = pending_cookie_of(&real.password_step("203.0.113.9"));
    assert_eq!(
        setup_said(&real.rig, &pending).as_deref(),
        Some("administrator")
    );
    for body in ["action=begin", "action=confirm&code=123456"] {
        let answer = real.factor("203.0.113.9", &[&pending], body);
        assert_eq!(answer.status, 403, "{body}");
        assert!(!answer.body.contains("otpauth://") && !answer.body.contains("svg class=\"qr\""));
    }
    assert_eq!(
        real.rig.accounts.factor_standing(&real.name, real.uid()),
        FactorStanding::NotEnrolled
    );
    assert!(
        !real.dir.join("totp.toml.pending").exists()
            || std::fs::read_to_string(real.dir.join("totp.toml.pending"))
                .unwrap()
                .trim()
                .is_empty(),
        "no setup was begun"
    );
}

#[test]
fn setting_a_code_up_in_a_sign_in_is_allowed_by_the_rule_that_names_it_where_it_names() {
    let real = real(
        &serde_json::json!({"rule": [
            {"purposes": ["enrol_first"], "networks": ["10.0.0.0/8"], "allow": [["password"]]},
            {"allow": [["password", "totp"]]},
        ]}),
        |_| {},
    );
    let outside = pending_cookie_of(&real.password_step("203.0.113.9"));
    let denied = real.factor("203.0.113.9", &[&outside], "action=begin");
    assert_eq!(denied.status, 403);
    assert!(!denied.body.contains("otpauth://"));
    let inside = pending_cookie_of(&real.password_step("10.1.2.3"));
    let begun = real.factor("10.1.2.3", &[&inside], "action=begin");
    assert_eq!(begun.status, 200, "{}", begun.body);
    assert!(begun.body.contains("otpauth://"));
}

#[test]
fn a_signed_in_person_is_asked_as_enrol_and_a_rule_for_enrol_first_does_not_let_them_in() {
    // The other way round: the sign-in rule names enrol_first only, so a session has no rule that lets it set a code up.
    let real = real(
        &serde_json::json!({"rule": [
            {"purposes": ["enrol_first"], "allow": [["password"]]},
            {"allow": [["password"]]},
        ]}),
        |_| {},
    );
    let session = session_cookie(&real.password_step("10.1.2.3"));
    let page = real.factor_page("10.1.2.3", &[&session]);
    assert!(page.body.contains("administrator"), "{}", page.body);
    assert_eq!(
        real.factor("10.1.2.3", &[&session], "action=begin").status,
        403
    );
}

#[test]
fn a_first_setup_during_a_sign_in_is_logged_at_warn() {
    let installed = capture_installed();
    let real = real(&first_use_may_set_up(), |_| {});
    let pending = pending_cookie_of(&real.password_step("10.1.2.3"));
    let begun = real.factor("10.1.2.3", &[&pending], "action=begin");
    let link = link_in(&begun.body);
    real.factor(
        "10.1.2.3",
        &[&pending],
        &format!("action=confirm&code={}", code_in(&link, 0)),
    );
    thread::sleep(Duration::from_millis(100));
    if installed {
        let log = logged();
        let line = log
            .lines()
            .find(|line| line.contains("during a sign-in") && line.contains("began setting up"))
            .expect("the setup is logged");
        assert!(line.contains("WARN"), "{line}");
        assert!(log.lines().any(|line| line.contains("WARN")
            && line.contains("set up a one-time code during a sign-in")));
    }
}

// ---- a reset reaches every use of a session ----

/// The administrator's way to give an account a new code, as `canoa portal factor enrol NAME` and then `--code` do it.
fn administrator_sets_up(real: &Real, ahead: i64) -> String {
    let accounts = &real.rig.accounts;
    let begun = accounts
        .begin_factor(&real.name, real.uid(), false)
        .unwrap();
    accounts
        .confirm_factor(&real.name, real.uid(), &code_in(&begun.uri, ahead))
        .unwrap();
    accounts.clear_reset(real.uid()).unwrap();
    begun.uri
}

fn enrolled(real: &Real) -> (String, String) {
    let pending = pending_cookie_of(&real.password_step("10.1.2.3"));
    let link = link_in(&real.factor("10.1.2.3", &[&pending], "action=begin").body);
    real.factor(
        "10.1.2.3",
        &[&pending],
        &format!("action=confirm&code={}", code_in(&link, 0)),
    );
    let again = pending_cookie_of(&real.password_step("10.1.2.3"));
    let signed = real.form(
        "10.1.2.3",
        &[&again],
        &format!("method=totp&code={}", code_in(&link, 1)),
    );
    (session_cookie(&signed), link)
}

#[test]
fn a_code_set_up_again_does_not_carry_the_sessions_made_with_the_one_it_replaced() {
    let real = real(&first_use_may_set_up(), |_| {});
    let (session, _) = enrolled(&real);
    assert_eq!(index_at(&real.rig, &session, Some("10.1.2.3")).status, 200);
    // The administrator resets the account and gives it a new code before the session is next used: it stands in no state the
    // account is in now, since the code that made it is not the account's.
    thread::sleep(Duration::from_millis(1100));
    assert_eq!(
        real.rig.accounts.reset_factor(&real.name, real.uid()),
        Ok(true)
    );
    administrator_sets_up(&real, 0);
    assert_eq!(
        real.rig.accounts.factor_standing(&real.name, real.uid()),
        FactorStanding::Enrolled
    );
    assert_eq!(index_at(&real.rig, &session, Some("10.1.2.3")).status, 401);
}

#[test]
fn a_reset_ends_the_channels_of_a_session_made_with_a_code_within_a_few_seconds() {
    let real = real(&first_use_may_set_up(), |_| {});
    let (session, _) = enrolled(&real);
    let origin = origin(&real.rig);
    let mut socket = open_channel(&real.rig, "/portal/ws/entry/x", &session, &origin).unwrap();
    assert!(exchange(&mut socket, b"a").ends_with("entry:a"));
    assert_eq!(
        real.rig.accounts.reset_factor(&real.name, real.uid()),
        Ok(true)
    );
    let ended = (0..90).any(|_| {
        thread::sleep(Duration::from_millis(100));
        socket
            .send(tungstenite::Message::Binary(b"b".to_vec().into()))
            .is_err()
            || socket.read().is_err()
    });
    assert!(ended, "the channel outlived the code that made its session");
}

#[test]
fn a_session_made_without_a_code_is_not_ended_by_anyones_reset() {
    let real = real(
        &serde_json::json!({"rule": [{"allow": [["password"]]}]}),
        |_| {},
    );
    let session = session_cookie(&real.password_step("10.1.2.3"));
    assert_eq!(
        real.rig.accounts.reset_factor(&real.name, real.uid()),
        Ok(false)
    );
    assert_eq!(index_at(&real.rig, &session, Some("10.1.2.3")).status, 200);
}

// ---- guessing at a person is logged, and bounded by the day ----

#[test]
fn the_persons_limit_tripping_is_logged_at_warn_without_a_name() {
    let installed = capture_installed();
    let rig = two_step_rig(|settings| settings.max_factor_failures_per_person = 2);
    let pending = first_step(&rig, "10.77.1.1");
    for _ in 0..3 {
        code_at(&rig, "10.77.1.1", &pending, "000000");
    }
    thread::sleep(Duration::from_millis(100));
    if installed {
        let log = logged();
        let line = log
            .lines()
            .find(|line| line.contains("may be guessed at") && line.contains("10.77.1.1"))
            .expect("the limit is logged");
        assert!(
            line.contains("WARN") && line.contains("10.77.1.1"),
            "{line}"
        );
        assert!(line.contains("alice"), "{line}");
    }
}

#[test]
fn a_guesser_who_keeps_under_the_windows_limit_is_stopped_by_the_days() {
    let rig = two_step_rig(|settings| {
        settings.max_factor_failures_per_person = 100;
        settings.max_factor_failures_per_day = 3;
        settings.factor_day = Duration::from_secs(3600);
        // The window is shorter than the day, so only the day's count still holds the failures.
        settings.failure_window = Duration::from_secs(60);
    });
    for _ in 0..3 {
        let pending = first_step(&rig, "10.1.2.3");
        assert_eq!(code_at(&rig, "10.1.2.3", &pending, "000000").status, 401);
        rig.inner.throttle.pass(60);
    }
    let pending = first_step(&rig, "10.1.2.3");
    let before = calls(&rig);
    let right = code_at(&rig, "10.1.2.3", &pending, "123456");
    assert_eq!(right.status, 401);
    assert!(set_to(&right, COOKIE).is_none());
    assert_eq!(
        calls(&rig),
        before,
        "the right code is not checked once the day's count is full"
    );
    rig.inner.throttle.pass(3600);
    let pending = first_step(&rig, "10.1.2.3");
    assert_eq!(code_at(&rig, "10.1.2.3", &pending, "123456").status, 303);
}

// ---- a code belongs to an account's name as well as its user id ----

#[test]
fn a_code_is_the_accounts_by_its_name_and_not_by_a_user_id_alone() {
    let real = real(&first_use_may_set_up(), |_| {});
    let accounts = &real.rig.accounts;
    let begun = accounts
        .begin_factor(&real.name, real.uid(), false)
        .unwrap();
    accounts
        .confirm_factor(&real.name, real.uid(), &code_in(&begun.uri, 0))
        .unwrap();
    // The same user id made again for another account has none of this one's, and is the administrator's to set up.
    assert_eq!(
        accounts.factor_standing("someone-else", real.uid()),
        FactorStanding::Reset
    );
    assert_eq!(
        accounts.check_code(
            "someone-else",
            real.uid(),
            Method::Totp,
            &code_in(&begun.uri, 1),
            &[]
        ),
        CodeCheck::Refused
    );
    assert_eq!(
        accounts.check_code(
            "someone-else",
            real.uid(),
            Method::RecoveryCode,
            &begun.codes[0],
            &[]
        ),
        CodeCheck::Refused
    );
    assert!(matches!(
        accounts.check_code(
            &real.name,
            real.uid(),
            Method::Totp,
            &code_in(&begun.uri, 1),
            &[]
        ),
        CodeCheck::Valid { .. }
    ));
    // The listing names the record by both, and a reset by that id takes it away for an account that is gone.
    let listed = accounts.list_factors().unwrap();
    assert_eq!(listed[0].id, format!("{}:{}", real.uid(), real.name));
    assert_eq!(accounts.reset_by_id(&listed[0].id), Ok(true));
    assert!(accounts.reset_by_id("not-a-key").is_err());
    assert!(accounts.reset_by_id("12:../x").is_err());
    assert_eq!(
        accounts.factor_standing(&real.name, real.uid()),
        FactorStanding::Reset
    );
    assert!(accounts.list_factors().unwrap()[0].reset);
}

// ---- the log of a test run ----

fn capture_installed() -> bool {
    static INSTALLED: OnceLock<bool> = OnceLock::new();
    *INSTALLED.get_or_init(|| {
        tracing::subscriber::set_global_default(
            tracing_subscriber::fmt()
                .with_writer(Capture)
                .with_ansi(false)
                .without_time()
                .with_max_level(tracing::Level::TRACE)
                .finish(),
        )
        .is_ok()
    })
}

fn logged() -> String {
    String::from_utf8_lossy(&LOG.get_or_init(Mutex::default).lock().unwrap()).into_owned()
}

#[test]
fn a_limit_tripping_is_warned_of_once_a_window_and_the_rest_are_said_at_info() {
    let installed = capture_installed();
    let rig = two_step_rig(|settings| {
        settings.max_factor_failures_per_person = 2;
        settings.failure_window = Duration::from_millis(900);
        settings.max_failures_per_pair = 100;
    });
    let pending = first_step(&rig, "10.88.2.1");
    // Two wrong codes fill the window; every try after is refused, and a guesser makes them in numbers.
    for _ in 0..5 {
        code_at(&rig, "10.88.2.1", &pending, "000000");
    }
    // The warning's own window is the portal's clock; the throttle's is moved on to match.
    thread::sleep(Duration::from_millis(1000));
    rig.inner.throttle.pass(1);
    let again = first_step(&rig, "10.88.2.1");
    for _ in 0..4 {
        code_at(&rig, "10.88.2.1", &again, "000000");
    }
    thread::sleep(Duration::from_millis(100));
    if installed {
        let log = logged();
        let warns = log
            .lines()
            .filter(|line| line.contains("10.88.2.1") && line.contains("may be guessed at"))
            .count();
        let infos = log
            .lines()
            .filter(|line| {
                line.contains("10.88.2.1")
                    && line.contains("INFO")
                    && line.contains("second-step try for alice")
            })
            .count();
        assert_eq!(warns, 2, "one in each window");
        assert!(
            infos >= 3,
            "the others are at info with the account: {infos}"
        );
    }
}

#[test]
fn an_unlock_clears_a_persons_counts_in_a_running_portal_once_and_failures_count_again_after() {
    let real = real(&first_use_may_set_up(), |settings| {
        settings.max_factor_failures_per_person = 2;
        settings.max_failures_per_pair = 100;
        settings.max_failures_per_address = 1000;
    });
    let pending = pending_cookie_of(&real.password_step("10.1.2.3"));
    let link = link_in(&real.factor("10.1.2.3", &[&pending], "action=begin").body);
    real.factor(
        "10.1.2.3",
        &[&pending],
        &format!("action=confirm&code={}", code_in(&link, 0)),
    );
    // Someone else's guesses fill the person's count.
    let trip = |from: &str| {
        let pending = pending_cookie_of(&real.password_step(from));
        for _ in 0..2 {
            real.form(from, &[&pending], "method=totp&code=000000");
        }
    };
    trip("10.9.1.1");
    let pending = pending_cookie_of(&real.password_step("10.1.2.3"));
    let refused = real.form(
        "10.1.2.3",
        &[&pending],
        &format!("method=totp&code={}", code_in(&link, 1)),
    );
    assert_eq!(refused.status, 401, "the person is locked out by the count");
    // The administrator's unlock, as `canoa portal factor unlock NAME` writes it.
    real.rig.accounts.unlock(&real.name, real.uid()).unwrap();
    let pending = pending_cookie_of(&real.password_step("10.1.2.3"));
    let signed = real.form(
        "10.1.2.3",
        &[&pending],
        &format!("method=totp&code={}", code_in(&link, 1)),
    );
    assert_eq!(signed.status, 303, "{}", signed.body);
    // The unlock is acted on once: failures after it count, and fill the count again.
    trip("10.9.1.2");
    let pending = pending_cookie_of(&real.password_step("10.1.2.3"));
    let refused = real.form(
        "10.1.2.3",
        &[&pending],
        &format!("method=totp&code={}", code_in(&link, 2)),
    );
    assert_eq!(refused.status, 401);
}

#[test]
fn a_code_table_that_cannot_be_read_answers_503_and_keeps_the_session_and_its_channel() {
    let real = real(&first_use_may_set_up(), |_| {});
    let (session, _) = enrolled(&real);
    let origin = origin(&real.rig);
    let mut socket = open_channel(&real.rig, "/portal/ws/entry/x", &session, &origin).unwrap();
    assert!(exchange(&mut socket, b"a").ends_with("entry:a"));
    let table = real.dir.join("totp.toml");
    let kept = std::fs::read(&table).unwrap();
    std::fs::write(&table, b"[[accounts\nnot a table").unwrap();
    // A request cannot be served, and says so; the session is not ended by what could not be read.
    assert_eq!(index_at(&real.rig, &session, Some("10.1.2.3")).status, 503);
    // A channel looks again every few seconds, finds it cannot tell, and stays.
    thread::sleep(Duration::from_millis(4000));
    assert!(
        exchange(&mut socket, b"b").ends_with("entry:b"),
        "the channel was ended by a read error"
    );
    std::fs::write(&table, kept).unwrap();
    assert_eq!(index_at(&real.rig, &session, Some("10.1.2.3")).status, 200);
}

// ---- replacing a code needs the code ----

fn replace_with(enrol: &[&str]) -> serde_json::Value {
    let enrol: Vec<_> = enrol.iter().map(|each| serde_json::json!(each)).collect();
    serde_json::json!({"rule": [
        {"purposes": ["enrol_first"], "allow": [["password"]]},
        {"purposes": ["enrol"], "allow": [enrol]},
        {"allow": [["password", "totp"], ["password", "recovery_code"]]},
    ]})
}

fn show_password(real: &Real, session: &str) -> String {
    let shown = real.factor(
        "10.1.2.3",
        &[session],
        &format!(
            "action=step&method=password&user={}&password={PASSWORD}",
            real.name
        ),
    );
    assert_eq!(shown.status, 200, "{}", shown.body);
    pending_cookie_of(&shown)
}

#[test]
fn a_person_with_a_code_cannot_replace_it_by_showing_a_password_alone() {
    let real = real(&replace_with(&["password"]), |_| {});
    let (session, _) = enrolled(&real);
    let enrol = show_password(&real, &session);
    let begun = real.factor("10.1.2.3", &[&session, &enrol], "action=begin");
    assert_ne!(begun.status, 200, "{}", begun.body);
    assert!(!begun.body.contains("otpauth://"));
    // The code in use stands and nothing waits to replace it.
    assert_eq!(
        real.rig.accounts.factor_standing(&real.name, real.uid()),
        FactorStanding::Enrolled
    );
    assert!(
        real.rig
            .accounts
            .list_factors()
            .unwrap()
            .iter()
            .all(|entry| !entry.waiting)
    );
}

#[test]
fn a_person_with_a_code_replaces_it_after_showing_the_code_again() {
    let real = real(&replace_with(&["password", "totp"]), |_| {});
    let (session, link) = enrolled(&real);
    let enrol = show_password(&real, &session);
    let shown = real.factor(
        "10.1.2.3",
        &[&session, &enrol],
        &format!("action=step&method=totp&code={}", code_in(&link, 2)),
    );
    assert_eq!(shown.status, 200, "{}", shown.body);
    let begun = real.factor("10.1.2.3", &[&session, &enrol], "action=begin");
    assert_eq!(begun.status, 200, "{}", begun.body);
    let fresh = link_in(&begun.body);
    assert_ne!(fresh, link);
    let done = real.factor(
        "10.1.2.3",
        &[&session, &enrol],
        &format!("action=confirm&code={}", code_in(&fresh, 0)),
    );
    assert_eq!(done.status, 200, "{}", done.body);
}

// ---- a code that cannot be read is a code there is ----

#[test]
fn a_person_whose_code_cannot_be_read_is_asked_for_it_and_never_let_in_on_the_password() {
    let real = real(&first_use_may_set_up(), |_| {});
    let (_, link) = enrolled(&real);
    let table = real.dir.join("totp.toml");
    std::fs::write(&table, b"[[accounts\nnot a table").unwrap();
    // The password is right, and is not enough: the sign-in waits for the code.
    let first = real.password_step("10.1.2.3");
    assert_eq!(
        (first.status, first.header("location")),
        (303, Some(LOGIN)),
        "{}",
        first.body
    );
    assert!(
        set_to(&first, COOKIE).is_none(),
        "no session on the password"
    );
    let pending = pending_cookie_of(&first);
    // Nobody is offered to set a code up in its place, and a setup is not begun.
    assert_ne!(setup_said(&real.rig, &pending).as_deref(), Some("link"));
    let begun = real.factor("10.1.2.3", &[&pending], "action=begin");
    assert_ne!(begun.status, 200, "{}", begun.body);
    assert!(!begun.body.contains("otpauth://"));
    // The right code cannot be checked either, and no answer is a session.
    for code in [code_in(&link, 2), "000000".to_owned()] {
        let tried = real.form("10.1.2.3", &[&pending], &format!("method=totp&code={code}"));
        assert_ne!(tried.status, 303, "{}", tried.body);
        assert!(set_to(&tried, COOKIE).is_none());
    }
}

// ---- a code an administrator disabled is not set up again over ----

#[test]
fn a_person_whose_code_an_administrator_disabled_is_told_a_new_one_does_not_lift_it() {
    use coqui_access::guatiao::library::Registry;
    use coqui_access::{AccountPut, Accounts as AccountKind};
    let real = real(&first_use_may_set_up(), |_| {});
    enrolled(&real);
    // The administrator's toggle, through the code provider's own account kind over the same table.
    let mut registry = Registry::new("seed", "0");
    registry.set_import_search(coqui_access::guatiao::library::ImportSearch::Library);
    registry.load_file(&plugin("coqui_access_totp")).unwrap();
    let mut totp = file_source(&real.dir.join("totp.toml"));
    totp["skew"] = 10.into();
    totp["issuer"] = "Canoa Test".into();
    let kind: Arc<dyn AccountKind> = Arc::new(
        registry
            .offer::<dyn AccountKind>("coqui_access_totp")
            .unwrap()
            .unwrap()
            .instantiate(&access_value(&totp))
            .unwrap(),
    );
    kind.put(AccountPut {
        name: format!("{}:{}", real.uid(), real.name),
        disabled: Some(true),
        ..AccountPut::default()
    })
    .unwrap();
    assert_eq!(
        real.rig.accounts.factor_standing(&real.name, real.uid()),
        FactorStanding::Disabled
    );
    let pending = pending_cookie_of(&real.password_step("10.1.2.3"));
    let words = Held::Disabled.words(Kept::Code);
    let page = real.factor_page("10.1.2.3", &[&pending]);
    assert!(page.body.contains(words), "{}", page.body);
    let begun = real.factor("10.1.2.3", &[&pending], "action=begin");
    assert_ne!(begun.status, 200, "{}", begun.body);
    assert!(!begun.body.contains("otpauth://"));
    assert!(begun.body.contains(words), "{}", begun.body);
    // Nor does the provider set one up over it when asked directly.
    assert!(matches!(
        real.rig.accounts.begin_factor(&real.name, real.uid(), true),
        Err(FactorError::Held(Held::Disabled))
    ));
}

/// What `GET /portal/methods` answers a browser at `from` holding `cookie`, read as JSON.
fn offered(rig: &Rig<Flow>, from: &str, cookie: Option<&str>) -> serde_json::Value {
    let mut extra = vec![("X-Forwarded-For", from.to_owned())];
    if let Some(cookie) = cookie {
        extra.push(("Cookie", cookie.to_owned()));
    }
    let answer = request(&proxied(rig), "GET", METHODS, &extra, "");
    assert_eq!(answer.status, 200, "{}", answer.body);
    serde_json::from_str(&answer.body).unwrap()
}

#[test]
fn the_methods_answer_the_first_step_again_once_a_sign_in_has_used_its_tries() {
    let rig = two_step_rig(|settings| {
        settings.max_pending_tries = 2;
        settings.max_factor_failures_per_person = 100;
    });
    let first = offered(&rig, "10.1.2.3", None);
    assert_eq!(first["next"], false);
    assert!(first.get("step").is_none() && first.get("ends_in_s").is_none());
    let pending = first_step(&rig, "10.1.2.3");
    let next = offered(&rig, "10.1.2.3", Some(&pending));
    assert_eq!(
        (&next["step"], &next["next"]),
        (&serde_json::json!("next"), &serde_json::json!(true))
    );
    let left = next["ends_in_s"].as_u64().expect("the seconds left");
    assert!(left > 0 && left <= 300, "{left}");
    for _ in 0..2 {
        let wrong = code_at(&rig, "10.1.2.3", &pending, "000000");
        assert_eq!(wrong.header("portal-refusal"), Some("code-wrong"));
        assert_eq!(
            wrong.header("portal-reason"),
            Some("failed"),
            "the shared word beside"
        );
    }
    // No try has ended it yet, but none is left: the page is back at the first step.
    let again = offered(&rig, "10.1.2.3", Some(&pending));
    assert_eq!(again["next"], false);
    assert!(again.get("step").is_none());
    assert_eq!(again["methods"], first["methods"]);
}

#[test]
fn a_sign_in_that_waits_is_kept_in_memory_and_a_restart_starts_it_over() {
    let rig = two_step_rig(|_| {});
    let pending = first_step(&rig, "10.1.2.3");
    assert_eq!(offered(&rig, "10.1.2.3", Some(&pending))["next"], true);
    rig.stopper.stop();
    let again = restarted(&rig);
    let answer = request(
        &proxied(&again),
        "GET",
        METHODS,
        &[("Cookie", pending.clone())],
        "",
    );
    let said: serde_json::Value = serde_json::from_str(&answer.body).unwrap();
    assert_eq!(said["next"], false);
}
