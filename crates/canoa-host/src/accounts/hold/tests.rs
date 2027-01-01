//! Tests of who holds a login: two computers that share a vault, how many at once, a hold freed or left, and a login changed elsewhere.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "tests name what they use from std"
)]

use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use canoa_guacara::hold::HoldPurpose;
use coqui_acp_api::{AccountKindInfo, AccountRenewal, Credentials, TakesRenewed};

use super::{Asked, take};
use crate::accounts::matching::Runs;
use crate::accounts::{Accounts, Held, Left, Refusal};
use crate::config::{AccountConfig, AccountKeeping};

mod another_vault;

struct Dir(PathBuf);

impl Dir {
    fn new(name: &str) -> Self {
        let dir = crate::test_isolation::temp_dir()
            .join(format!("canoa-hold-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("a directory");
        Self(dir)
    }

    /// The accounts of the computer `name`, whose logins are in the one vault of this directory.
    fn computer(&self, name: &str) -> Arc<Accounts> {
        Accounts::in_file_of(self.0.join(name), &self.0)
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// A login's file that expires at `ends`.
fn login(token: &str) -> Credentials {
    Credentials::from_iter([("credentials_file", format!("{{\"token\":\"{token}\"}}"))])
}

fn account(keeping: AccountKeeping) -> AccountConfig {
    let mut account = AccountConfig::local("claude");
    account.owner = None;
    account.kind = "claude-login".to_owned();
    account.id = "a".to_owned();
    account.keeping = keeping;
    account
}

fn rotating() -> AccountKindInfo {
    let mut info = AccountKindInfo::new("claude-login", "Claude");
    info.rotates = true;
    info.state_dir = true;
    info.takes_renewed = Some(TakesRenewed::ReadsFile);
    info
}

fn begin(accounts: &Arc<Accounts>, account: &AccountConfig, holder: &str) -> Result<Held, Refusal> {
    let runs = Runs::plain("claude");
    accounts.begin("work", account, &rotating(), runs, holder)
}

fn refused(result: Result<Held, Refusal>) -> String {
    match result {
        Err(Refusal::InUse(who)) => who,
        other => panic!("a refusal that names who, not {other:?}"),
    }
}

#[test]
fn a_login_in_use_on_one_computer_is_refused_on_another_by_the_name_of_who_uses_it() {
    let dir = Dir::new("two");
    let (one, two) = (dir.computer("one"), dir.computer("two"));
    one.store_login("a", &login("1"), None).expect("stored");
    let account = account(AccountKeeping::default());
    let held = begin(&one, &account, "a connection to Claude").expect("held");
    let who = refused(begin(&two, &account, "another"));
    assert!(
        who.starts_with("a connection to Claude (Canoa on "),
        "{who}"
    );
    assert!(two.held("a"));
    assert!(
        two.exclusive("a").is_err(),
        "nor is it signed in again there"
    );
    let holders = two.holders("a").expect("asked");
    assert_eq!(holders.len(), 1, "{holders:?}");
    assert!(!holders[0].renews);
    drop(held);
    assert!(two.holders("a").expect("asked").is_empty());
    drop(begin(&two, &account, "another").expect("held after"));
}

#[test]
fn as_many_as_the_account_says_use_a_login_at_once() {
    let dir = Dir::new("many");
    let accounts = dir.computer("one");
    accounts
        .store_login("a", &login("1"), None)
        .expect("stored");
    let keeping = AccountKeeping {
        uses_at_once: Some(2),
        ..AccountKeeping::default()
    };
    let account = account(keeping);
    let first = begin(&accounts, &account, "one").expect("held");
    assert!(!first.rotates(), "its session is not the only one");
    let _second = begin(&accounts, &account, "two").expect("held too");
    let who = refused(begin(&accounts, &account, "three"));
    assert!(who.contains("one (") && who.contains("two ("), "{who}");
    // The login says so to every program that shares the vault.
    let kept = accounts.load("a").expect("read").expect("there");
    assert_eq!(kept.uses_at_once, Some(2));
}

#[test]
fn a_hold_a_person_frees_lets_the_next_one_in() {
    let dir = Dir::new("free");
    let (one, two) = (dir.computer("one"), dir.computer("two"));
    one.store_login("a", &login("1"), None).expect("stored");
    let account = account(AccountKeeping::default());
    let _held = begin(&one, &account, "one").expect("held");
    let holder = two.holders("a").expect("asked").remove(0);
    two.free("a", &holder.id).expect("freed");
    drop(begin(&two, &account, "two").expect("held now"));
}

#[test]
fn what_a_killed_program_of_this_home_left_is_not_waited_for() {
    let dir = Dir::new("left");
    let accounts = dir.computer("one");
    accounts
        .store_login("a", &login("1"), None)
        .expect("stored");
    let account = account(AccountKeeping::default());
    drop(begin(&accounts, &account, "one").expect("held"));
    // As a killed program leaves it: the hold in the vault, its note, and nobody at the lease file.
    let place = accounts.place("a");
    let Ok(Asked::Taken(claim, answer)) =
        take(&place, HoldPurpose::Use, "a killed program", Duration::ZERO)
    else {
        panic!("the hold is taken");
    };
    Left(&accounts.account_dir("a")).note("a killed program", &answer);
    core::mem::forget(claim);
    assert!(accounts.held("a"));
    drop(begin(&accounts, &account, "two").expect("held at once"));
}

#[test]
fn a_login_changed_on_another_computer_reaches_the_session_that_runs_on_it() {
    let dir = Dir::new("heard");
    let (one, two) = (dir.computer("one"), dir.computer("two"));
    one.store_login("a", &login("1"), None).expect("stored");
    let _held = begin(&one, &account(AccountKeeping::default()), "one").expect("held");
    let revision = one.load("a").expect("read").expect("there").revision;
    let from = revision.parse().expect("a number");
    // The other computer heard of a renewal: whoever notices, writes.
    two.renewed(1, "a", &AccountRenewal::new("a", from, 1, login("2")));
    let file = one.state_dir("a").join(".credentials.json");
    let until = Instant::now() + Duration::from_secs(30);
    let text = loop {
        match fs::read_to_string(&file) {
            Ok(text) => break text,
            Err(_) if Instant::now() < until => std::thread::sleep(Duration::from_millis(50)),
            Err(error) => panic!("the session was not handed the login: {error}"),
        }
    };
    assert_eq!(text, "{\"token\":\"2\"}");
}

#[test]
fn a_renewal_older_than_the_vaults_is_not_kept_and_the_session_is_handed_the_vaults() {
    let dir = Dir::new("older");
    let (one, two) = (dir.computer("one"), dir.computer("two"));
    let ends = |hour: u8| Some(format!("2099-01-01T{hour:02}:00:00Z"));
    one.store_login("a", &login("1"), ends(1)).expect("stored");
    let _held = begin(&one, &account(AccountKeeping::default()), "one").expect("held");
    let from = one.load("a").expect("read").expect("there").revision;
    let from = from.parse().expect("a number");
    let renewal = |token: &str, hour: u8| {
        let mut renewal = AccountRenewal::new("a", from, 1, login(token));
        renewal.expires_at = ends(hour);
        renewal
    };
    two.renewed(1, "a", &renewal("newest", 9));
    one.renewed(1, "a", &renewal("older", 5));
    let kept = one.load("a").expect("read").expect("there");
    assert_eq!(
        kept.parts["credentials_file"].expose(),
        "{\"token\":\"newest\"}"
    );
    let file = one.state_dir("a").join(".credentials.json");
    let text = fs::read_to_string(file).expect("handed on");
    assert_eq!(text, "{\"token\":\"newest\"}");
}

#[test]
fn an_account_whose_vault_is_locked_is_refused_by_the_name_of_the_vault() {
    let dir = Dir::new("locked");
    let path = dir
        .0
        .join("shared.guacara")
        .to_string_lossy()
        .replace('\\', "/");
    let text = format!(
        "[secrets]\naccounts = \"file\"\n[secrets.providers.shared]\nprovider = \"file\"\npath = \"{path}\"\ncreate = true\n\
         [host.accounts.work]\nkind = \"claude-login\"\nid = \"a\"\nvault = \"shared\"\nitem = \"the-login\"\n\
         [host.accounts.own]\nkind = \"claude-login\"\nid = \"b\"\n"
    );
    let config = crate::config::Config::from_str_in(&text, &dir.0).expect("parses");
    let none = || Err("no store".to_owned());
    let accounts = Accounts::open_probing(&config, &dir.0, &none).expect("opens");
    accounts
        .store_login("b", &login("1"), None)
        .expect("stored");
    match begin(&accounts, &config.accounts["work"], "one") {
        Err(Refusal::Login(why)) => assert!(why.contains("the vault shared"), "{why}"),
        other => panic!("{other:?}"),
    }
    // The other account's vault is not touched by that.
    drop(begin(&accounts, &config.accounts["own"], "one").expect("held"));
}
