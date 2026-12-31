//! The login of an account in a vault: a sealed file of the test's own, opened by a key.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "files are std's"
)]

use core::time::Duration;
use std::path::PathBuf;

use canoa_guacara::hold::{HoldAct, HoldPurpose, Holding, Known};
use canoa_guacara::{GuacaraSecrets, Login, Trouble, built_in, offered};
use coqui_acp_api::guatiao::{Alloc, Secret};
use guacara::guacara_api::Outcome;
use serde_json::json;

const KEY: &str = "AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8=";
const NOW: Duration = Duration::ZERO;

struct Dir(PathBuf);

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn dir(name: &str) -> Dir {
    let path = std::env::temp_dir().join(format!("canoa-login-{}-{name}", std::process::id()));
    std::fs::create_dir_all(&path).expect("a folder");
    Dir(path)
}

fn open(dir: &Dir, place: &str) -> GuacaraSecrets {
    let registry = built_in().expect("registered");
    let file = offered(&registry)
        .into_iter()
        .find(|each| each.id() == "file")
        .expect("offered under its own id");
    let settings = json!({"path": dir.0.join("vault.guacara"), "create": true, "key": KEY});
    let settings = guatiao_serde::adapt::to_value_in(&settings, Alloc::rust()).expect("a value");
    file.open(place, None, &settings).expect("opens")
}

fn login() -> Login {
    let mut login = Login::default();
    login.kind = Some("codex-chatgpt".to_owned());
    login.expires_at = Some("2030-01-02T03:04:05Z".to_owned());
    login.username = Some("ana@example.org".to_owned());
    login.uses_at_once = Some(1);
    let parts = [("auth_file", "{\"a\": 1}"), ("extra", "old")];
    login.parts = parts
        .map(|(name, value)| (name.to_owned(), Secret::new(value.to_owned())))
        .into();
    login
}

fn part(login: &Login, name: &str) -> Option<String> {
    login.parts.get(name).map(|value| value.expose().clone())
}

#[test]
fn a_login_is_one_item_that_another_opening_of_the_vault_reads_whole() {
    let dir = dir("whole");
    let one = open(&dir, "whole-one");
    assert!(one.login("ana").expect("read").is_none());
    let revision = one.keep_login("ana", &login(), None).expect("kept");
    let read = open(&dir, "whole-two")
        .login("ana")
        .expect("read")
        .expect("there");
    assert_eq!(read.revision, revision);
    assert_eq!(read.kind.as_deref(), Some("codex-chatgpt"));
    assert_eq!(read.expires_at.as_deref(), Some("2030-01-02T03:04:05Z"));
    assert_eq!(read.username.as_deref(), Some("ana@example.org"));
    assert_eq!(read.uses_at_once, Some(1));
    assert!(!read.needs_sign_in);
    assert_eq!(read.parts.len(), 2);
    assert_eq!(part(&read, "auth_file").as_deref(), Some("{\"a\": 1}"));
    assert!(!format!("{read:?}").contains("old"), "no value is shown");

    let mut next = read;
    next.parts.remove("extra");
    next.needs_sign_in = true;
    next.uses_at_once = None;
    let after = one.keep_login("ana", &next, None).expect("kept");
    assert_ne!(after, revision);
    let read = one.login("ana").expect("read").expect("there");
    assert!(read.needs_sign_in && read.uses_at_once.is_none());
    assert_eq!(part(&read, "extra"), None, "a part that is gone goes");
    // What was read before is not kept over what is there now.
    assert_eq!(one.keep_login("ana", &next, None), Err(Trouble::Conflict));
    assert_eq!(
        one.keep_login("ana", &login(), None),
        Err(Trouble::Conflict)
    );
    one.forget_login("ana", None).expect("gone");
    one.forget_login("ana", None)
        .expect("not there is no error");
    assert!(one.login("ana").expect("read").is_none());
}

#[test]
fn a_part_called_as_a_field_that_tells_stays_the_part() {
    let dir = dir("names");
    let vault = open(&dir, "names");
    let mut odd = login();
    odd.parts
        .insert("username".to_owned(), Secret::new("typed".to_owned()));
    vault.keep_login("ana", &odd, None).expect("kept");
    let read = vault.login("ana").expect("read").expect("there");
    assert_eq!(part(&read, "username").as_deref(), Some("typed"));
    assert_eq!(read.username, None);
}

#[test]
fn one_renews_at_a_time_and_a_write_without_the_hold_waits() {
    let dir = dir("hold");
    let (one, two) = (open(&dir, "hold-one"), open(&dir, "hold-two"));
    assert!(one.can_hold());
    let revision = one.keep_login("ana", &login(), None).expect("kept");
    let take = |name: &str| {
        let mut holding = Holding::new("ana", HoldAct::Take, HoldPurpose::Renew);
        holding.holder = Some(name.to_owned());
        holding
    };
    let held = one.hold(take("one"), NOW).expect("answered");
    assert_eq!(held.outcome, Outcome::Done);
    let hold = held.hold.expect("a hold");
    let other = two.hold(take("two"), NOW).expect("answered");
    assert_eq!(other.outcome, Outcome::Waiting);
    assert!(other.holders.iter().any(|holder| holder.name == "one"));

    let mut next = login();
    next.revision = revision;
    next.parts
        .insert("extra".to_owned(), Secret::new("new".to_owned()));
    let refused = two.keep_login("ana", &next, None);
    assert!(matches!(refused, Err(Trouble::Waiting(_))), "{refused:?}");
    one.keep_login("ana", &next, Some(&hold)).expect("kept");
    let end = Holding::new("ana", HoldAct::Release, HoldPurpose::Renew).naming(hold);
    one.hold(end, NOW).expect("released");
    let held = two.hold(take("two"), NOW).expect("answered");
    assert_eq!(held.outcome, Outcome::Done);
}

#[test]
fn a_change_made_elsewhere_is_news() {
    let dir = dir("news");
    let (one, two) = (open(&dir, "news-one"), open(&dir, "news-two"));
    let revision = one.keep_login("ana", &login(), None).expect("kept");
    let known = || vec![Known::new("ana", Some(revision.clone()))];
    assert!(two.watch(known(), NOW).expect("answered").is_empty());
    let mut next = login();
    next.revision.clone_from(&revision);
    let after = one.keep_login("ana", &next, None).expect("kept");
    let news = two.watch(known(), NOW).expect("answered");
    assert_eq!(news.len(), 1);
    assert_eq!(news[0].revision.as_ref(), Some(&after));
}
