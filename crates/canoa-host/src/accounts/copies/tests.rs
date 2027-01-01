//! Tests of sessions on copies of a login, with a stand-in provider: who has what, who renews, and what a person reads when nobody can.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "tests name what they use from std"
)]

use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Instant;

use coqui_acp_api::guatiao::library::{Object, ProviderError};
use coqui_acp_api::{
    AccountKeeper, AccountModelsQuery, AccountOffer, AccountProviderInfo, AccountRef, AccountUsage,
    AccountUsageQuery, AccountWatch, LoginOutcome, LoginPrompter, LoginRequest, ModelListing,
    ProcessSpawner, RenewReport, SessionCopy, SignedInCheck, SignedInQuery, TakesRenewed,
    WatchRequest,
};

use super::*;

/// The login the stand-in keeps: `NAME refresh END`, of which a copy is `NAME END`.
fn login(name: &str, ends: OffsetDateTime) -> Credentials {
    Credentials::from_iter([(
        "credentials_file",
        format!("{name} refresh {}", written(ends)),
    )])
}

fn written(at: OffsetDateTime) -> String {
    let form = &time::format_description::well_known::Rfc3339;
    at.format(form).expect("a time")
}

fn soon(seconds: i64) -> OffsetDateTime {
    OffsetDateTime::now_utc() + time::Duration::seconds(seconds)
}

/// Renews to a login of an hour, unless it is told to refuse.
#[derive(Default)]
struct Standin {
    refuses: AtomicBool,
    without_copies: bool,
    renewed: AtomicU64,
}

fn refused<T>() -> Result<T, ProviderError> {
    Err(canoa::status::unsupported("a stand-in"))
}

impl coqui_acp_api::AccountProviderOffers for Standin {}

impl AccountProvider for Standin {
    fn describe(&self) -> Result<AccountProviderInfo, ProviderError> {
        refused()
    }
    fn offers(&self) -> Result<AccountOffer, ProviderError> {
        refused()
    }
    fn provides(&self, _: AccountRef) -> Result<Vec<String>, ProviderError> {
        refused()
    }
    fn login(
        &self,
        _: LoginRequest,
        _: Object<dyn ProcessSpawner>,
        _: Object<dyn LoginPrompter>,
    ) -> Result<LoginOutcome, ProviderError> {
        refused()
    }
    fn session_copy(&self, request: SessionCopyRequest) -> Result<SessionCopy, ProviderError> {
        if self.without_copies {
            return refused();
        }
        let credentials = request.account.credentials.expose();
        let text = credentials.get("credentials_file").expect("a login");
        let (name, ends) = text.split_once(" refresh ").expect("the kept login");
        let mut copy = SessionCopy::new(Credentials::from_iter([(
            "credentials_file",
            format!("{name} {ends}"),
        )]));
        copy.expires_at = Some(ends.to_owned());
        Ok(copy)
    }
    fn renew(
        &self,
        request: RenewRequest,
        _: Object<dyn ProcessSpawner>,
    ) -> Result<RenewReport, ProviderError> {
        // The kept login is where the kind's program looks for it, and in no session's directory.
        let dir = PathBuf::from(request.account.state_dir.expect("a directory"));
        assert!(dir.ends_with("renewal/state"), "{}", dir.display());
        let there = fs::read_to_string(dir.join(".credentials.json")).expect("the login");
        assert!(there.contains(" refresh "), "{there}");
        if self.refuses.load(Ordering::SeqCst) {
            return Ok(RenewReport::unchanged("the service says no"));
        }
        let number = self.renewed.fetch_add(1, Ordering::SeqCst) + 1;
        let ends = soon(3600);
        let mut report = RenewReport::renewed(login(&format!("new-{number}"), ends));
        report.expires_at = Some(written(ends));
        Ok(report)
    }
    fn watch(
        &self,
        _: WatchRequest,
        _: Object<dyn ProcessSpawner>,
        _: Object<dyn AccountKeeper>,
    ) -> Result<Object<dyn AccountWatch>, ProviderError> {
        refused()
    }
    fn usage(
        &self,
        _: AccountUsageQuery,
        _: Object<dyn ProcessSpawner>,
        _: Object<dyn AccountKeeper>,
    ) -> Result<AccountUsage, ProviderError> {
        refused()
    }
    fn models(
        &self,
        _: AccountModelsQuery,
        _: Object<dyn ProcessSpawner>,
        _: Object<dyn AccountKeeper>,
    ) -> Result<ModelListing, ProviderError> {
        refused()
    }
    fn signed_in(&self, _: SignedInQuery) -> Result<SignedInCheck, ProviderError> {
        refused()
    }
}

struct Rig {
    dir: PathBuf,
    accounts: Arc<Accounts>,
    standin: Arc<Standin>,
    provider: Arc<dyn AccountProvider>,
    account: AccountConfig,
}

impl Drop for Rig {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

impl Rig {
    /// An account whose sessions run on copies, with a login that ends at `ends`.
    fn new(name: &str, ends: OffsetDateTime, standin: Standin) -> Self {
        let dir = crate::test_isolation::temp_dir()
            .join(format!("canoa-copies-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let accounts = Accounts::in_files(&dir);
        accounts
            .store_login("a", &login("first", ends), Some(written(ends)))
            .expect("stored");
        let mut account = AccountConfig::local("claude");
        account.owner = None;
        account.kind = "claude-login".to_owned();
        account.id = "a".to_owned();
        account.keeping.session_copies = true;
        let standin = Arc::new(standin);
        Self {
            dir,
            accounts,
            provider: Arc::clone(&standin) as Arc<dyn AccountProvider>,
            standin,
            account,
        }
    }

    fn begin(&self, holder: &str) -> Result<Held, Refusal> {
        self.begin_as(&self.account, holder)
    }

    fn begin_as(&self, account: &AccountConfig, holder: &str) -> Result<Held, Refusal> {
        let mut info = AccountKindInfo::new("claude-login", "Claude");
        info.rotates = true;
        info.state_dir = true;
        info.takes_renewed = Some(TakesRenewed::ReadsFile);
        let mut runs = Runs::plain("claude");
        runs.provider = Some(&self.provider);
        self.accounts.begin("work", account, &info, runs, holder)
    }

    fn kept(&self) -> Record {
        self.accounts.load("a").expect("read").expect("there")
    }
}

fn given(held: &Held) -> String {
    let grant = held.grant();
    let given = grant.credentials.expose().get("credentials_file");
    given.expect("a login").to_owned()
}

#[test]
fn sessions_share_one_login_by_copies_that_cannot_renew_it() {
    let rig = Rig::new("share", soon(3600), Standin::default());
    let one = rig.begin("one").expect("held");
    let two = rig.begin("two").expect("held too");
    for held in [&one, &two] {
        assert!(!given(held).contains("refresh"), "{}", given(held));
        assert!(!held.rotates());
        let dir = held.grant().state_dir.expect("a directory");
        assert!(PathBuf::from(dir).ends_with("copies/state"));
    }
    assert_eq!(rig.kept().uses_at_once, None);
    assert!(!rig.accounts.held("a"));
    assert_eq!(rig.accounts.holders("a").expect("asked").len(), 2);
    // What a session's program does to its copy is never kept.
    let from = one.revision();
    let theirs = login("theirs", soon(7200));
    one.keeper(1)
        .renewed(coqui_acp_api::AccountRenewal::new("a", from, 1, theirs))
        .expect("heard");
    assert!(
        rig.kept().parts["credentials_file"]
            .expose()
            .starts_with("first ")
    );
}

#[test]
fn a_changed_place_is_taken_when_no_session_runs_on_the_login() {
    let rig = Rig::new("moved", soon(3600), Standin::default());
    let mut moved = rig.account.clone();
    moved.keeping.item = Some("elsewhere".to_owned());
    let one = rig.begin("one").expect("held");
    let two = rig.begin_as(&moved, "two").expect("where it is still");
    assert_eq!(given(&two), given(&one));
    // What the running sessions need renewed is found and kept where they have it.
    one.copies.as_ref().expect("copies").renew().expect("done");
    assert!(
        rig.kept().parts["credentials_file"]
            .expose()
            .starts_with("new-1 refresh ")
    );
    drop((one, two));
    match rig.begin_as(&moved, "three") {
        Err(Refusal::NoCredentials) => {}
        other => panic!("{other:?}"),
    }
}

#[test]
fn turning_copies_off_refuses_a_session_while_copies_run() {
    let rig = Rig::new("off", soon(3600), Standin::default());
    let mut without = rig.account.clone();
    without.keeping.session_copies = false;
    let one = rig.begin("one").expect("held");
    match rig.begin_as(&without, "two") {
        Err(Refusal::InUse(who)) => assert!(who.contains("one"), "{who}"),
        other => panic!("{other:?}"),
    }
    drop(one);
    let two = rig.begin_as(&without, "two").expect("held");
    assert!(given(&two).contains("refresh"), "{}", given(&two));
}

#[test]
fn the_host_renews_ahead_of_the_end_and_hands_the_new_copy_on() {
    // Less than the time a renewal begins before the end.
    let rig = Rig::new("ahead", soon(200), Standin::default());
    let _held = rig.begin("one").expect("held");
    let file = rig.accounts.copies_dir("a").join(".credentials.json");
    let until = Instant::now() + Duration::from_secs(30);
    let handed = loop {
        match fs::read_to_string(&file) {
            Ok(text) if text.starts_with("new-1 ") => break text,
            _ if Instant::now() < until => thread::sleep(Duration::from_millis(50)),
            other => panic!("no new copy came: {other:?}"),
        }
    };
    assert!(!handed.contains("refresh"), "{handed}");
    let kept = rig.kept();
    assert!(
        kept.parts["credentials_file"]
            .expose()
            .starts_with("new-1 refresh ")
    );
    assert_eq!(rig.standin.renewed.load(Ordering::SeqCst), 1);
    let left = rig
        .accounts
        .account_dir("a")
        .join("renewal/state/.credentials.json");
    assert!(!left.exists(), "the kept login stays in no file");
}

#[test]
fn a_login_that_ended_is_renewed_before_a_session_begins_and_the_refusal_says_why_it_was_not() {
    let rig = Rig::new("ended", soon(-60), Standin::default());
    rig.standin.refuses.store(true, Ordering::SeqCst);
    match rig.begin("one") {
        Err(Refusal::Login(why)) => assert!(
            why.contains("account work") && why.contains("the service says no"),
            "{why}"
        ),
        other => panic!("{other:?}"),
    }
    assert!(rig.accounts.holders("a").expect("asked").is_empty());
    rig.standin.refuses.store(false, Ordering::SeqCst);
    let held = rig.begin("one").expect("held");
    assert!(given(&held).starts_with("new-1 "), "{}", given(&held));
}

#[test]
fn a_kind_without_copies_is_held_by_one_at_a_time() {
    let standin = Standin {
        without_copies: true,
        ..Standin::default()
    };
    let rig = Rig::new("without", soon(3600), standin);
    let one = rig.begin("one").expect("held");
    assert!(one.rotates() && given(&one).contains("refresh"));
    assert!(matches!(rig.begin("two"), Err(Refusal::InUse(_))));
}

/// Copies that ended and that nobody could renew, for a test of what a session is told.
pub(crate) fn ended() -> (impl Drop, Arc<Copies>) {
    let rig = Rig::new("words", soon(3600), Standin::default());
    let held = rig.begin("one").expect("held");
    let copies = Arc::clone(held.copies().expect("copies"));
    {
        let mut now = copies.now();
        now.ends = Some(soon(-1));
        now.why = Some("the service says no".to_owned());
    }
    struct Kept(
        #[expect(dead_code, reason = "held until the test ends")] Held,
        Rig,
    );
    impl Drop for Kept {
        fn drop(&mut self) {
            let _ = &self.1;
        }
    }
    (Kept(held, rig), copies)
}
