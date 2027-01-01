//! The setup against a ground of its own: phases, answers, what stays blocked and what a key without the grant sees.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "tests name what they use from std"
)]

use std::collections::BTreeSet;
use std::sync::mpsc::channel;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use canoa::setup::Need;
use serde_json::json;

use super::*;

const CANARY: &str = "canary-secret-value-7f3a";

#[derive(Default)]
struct Held {
    secrets: BTreeSet<String>,
    settings: BTreeSet<String>,
    unlocked: BTreeSet<String>,
    signed_in: BTreeSet<String>,
    routes: BTreeSet<String>,
    marks: Marks,
    written: Vec<(String, Json)>,
    /// What each secret was given as, by id.
    texts: std::collections::BTreeMap<String, String>,
}

pub(crate) struct Fake {
    declared: Mutex<Vec<Declared>>,
    locked: Mutex<Vec<Locked>>,
    daemons: Mutex<Vec<(String, String)>>,
    config: bool,
    held: Mutex<Held>,
}

impl Fake {
    pub(crate) fn new(config: bool, needs: Vec<Need>) -> Arc<Self> {
        Arc::new(Self {
            declared: Mutex::new(
                needs
                    .into_iter()
                    .map(|need| Declared {
                        extension: "proxy".to_owned(),
                        title: "Local proxy".to_owned(),
                        need,
                    })
                    .collect(),
            ),
            locked: Mutex::new(Vec::new()),
            daemons: Mutex::new(Vec::new()),
            config,
            held: Mutex::new(Held::default()),
        })
    }

    fn held(&self) -> std::sync::MutexGuard<'_, Held> {
        self.held.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Ground for Fake {
    fn declared(&self) -> Vec<Declared> {
        self.declared
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
    fn secret_held(&self, id: &str) -> bool {
        self.held().secrets.contains(id)
    }
    fn setting_held(&self, path: &str) -> bool {
        self.held().settings.contains(path)
    }
    fn locked(&self) -> Vec<Locked> {
        self.locked
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
    fn unlocked(&self, name: &str) -> bool {
        self.held().unlocked.contains(name)
    }
    fn signed_in(&self, id: &str) -> bool {
        self.held().signed_in.contains(id)
    }
    fn route_ready(&self, name: &str) -> bool {
        self.held().routes.contains(name)
    }
    fn daemons(&self) -> Vec<(String, String)> {
        self.daemons
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
    fn has_config(&self) -> bool {
        self.config
    }
    fn marks(&self) -> Marks {
        self.held().marks.clone()
    }
    fn write_marks(&self, marks: &Marks) -> Result<(), String> {
        self.held().marks = marks.clone();
        Ok(())
    }
    fn put_secret(&self, id: &str, value: &str) -> Result<(), String> {
        let mut held = self.held();
        held.secrets.insert(id.to_owned());
        held.texts.insert(id.to_owned(), value.to_owned());
        Ok(())
    }
    fn put_setting(&self, path: &str, value: &Json) -> Result<(), String> {
        if path.starts_with("enforced.") {
            return Err(format!(
                "{path} is set by an extension and cannot be changed here"
            ));
        }
        let mut held = self.held();
        held.settings.insert(path.to_owned());
        held.written.push((path.to_owned(), value.clone()));
        Ok(())
    }
    fn unlock(&self, name: &str, secret: Option<&str>) -> Result<(), String> {
        if secret == Some("right") {
            self.held().unlocked.insert(name.to_owned());
            self.locked
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .clear();
            Ok(())
        } else {
            Err("a wrong secret: the store is still locked".to_owned())
        }
    }
}

pub(crate) fn upstream() -> Need {
    Need::secret(
        "upstream_password",
        "The upstream proxy's password",
        "corp_pw",
    )
    .blocking("daemon:proxy/proxy")
}

#[test]
fn a_home_with_no_canoa_cfg_and_a_missing_secret_is_a_first_start_that_ends_when_the_secret_is_stored()
 {
    let ground = Fake::new(false, vec![upstream()]);
    let setup = Setup::new(ground.clone());
    let state = setup.state();
    assert_eq!(state.phase, Phase::FirstStart);
    assert_eq!(state.needs.len(), 1);
    assert_eq!(state.needs[0].id, "proxy.upstream_password");
    assert_eq!(state.needs[0].state, NeedState::Unmet);
    assert_eq!(state.blocked[0].what, "daemon:proxy/proxy");
    assert!(state.blocked[0].why.contains("upstream proxy's password"));
    assert_eq!(
        state.line(),
        json!({"setup": {"phase": "first_start", "unmet": ["proxy.upstream_password"]}})
    );

    let answer = setup
        .submit("proxy.upstream_password", &json!({"value": CANARY}))
        .expect("stored");
    assert_eq!(answer.result, "stored");
    assert_eq!(answer.state.phase, Phase::Ready);
    assert!(answer.state.blocked.is_empty());
    assert!(
        ground.held().marks.done,
        "the first start is recorded as over"
    );
    let said = serde_json::to_string(&answered_json(&answer)).unwrap_or_default();
    assert!(!said.contains(CANARY), "the answer never holds the secret");
    assert_eq!(setup.state().phase, Phase::Ready);
}

fn answered_json(answer: &Answered) -> Json {
    json!({"result": answer.result, "state": serde_json::to_value(&answer.state).unwrap_or(Json::Null)})
}

fn identity() -> Need {
    Need::secret("identity_1", "The client identity", "corp_identity")
        .asking_file()
        .required()
}

#[test]
fn a_secret_takes_a_file_a_text_file_as_its_text_and_any_other_as_base64() {
    use data_encoding::BASE64;
    let ground = Fake::new(true, vec![identity()]);
    let setup = Setup::new(ground.clone());
    let pem = "-----BEGIN CERTIFICATE-----\nAAAA\n-----END CERTIFICATE-----\n";
    let answer = setup
        .submit(
            "proxy.identity_1",
            &json!({"file": BASE64.encode(pem.as_bytes())}),
        )
        .expect("a text file is stored");
    assert_eq!(answer.result, "stored");
    assert_eq!(ground.held().texts["corp_identity"], pem);
    assert_eq!(answer.state.phase, Phase::Ready);

    // A PKCS#12 file is binary: it is kept as base64, the text its reader takes.
    let binary = [0x30_u8, 0x82, 0x01, 0xFF, 0x00, 0x80, 0xFE];
    setup
        .submit("proxy.identity_1", &json!({"file": BASE64.encode(&binary)}))
        .expect("a binary file is stored");
    assert_eq!(ground.held().texts["corp_identity"], BASE64.encode(&binary));
}

#[test]
fn a_file_that_is_empty_not_base64_or_given_with_a_value_is_refused_without_quoting_it() {
    let ground = Fake::new(true, vec![identity()]);
    let setup = Setup::new(ground.clone());
    for given in [
        json!({"file": ""}),
        json!({"file": CANARY}),
        json!({"file": "QUJD", "value": CANARY}),
        json!({"file": 7}),
    ] {
        let refused = setup
            .submit("proxy.identity_1", &given)
            .expect_err("refused");
        let Failure::Values(why) = refused else {
            panic!("{refused:?}")
        };
        assert!(!why.contains(CANARY), "{why}");
    }
    assert!(ground.held().texts.is_empty(), "nothing was stored");
}

#[test]
fn a_need_that_takes_a_file_says_so_in_the_state_the_application_reads() {
    let setup = Setup::new(Fake::new(true, vec![identity(), upstream()]));
    let state = serde_json::to_value(setup.state()).unwrap();
    assert_eq!(state["needs"][0]["schema"]["format"], "binary");
    assert!(state["needs"][1].get("schema").is_none());
}

#[test]
fn the_same_need_on_a_home_that_has_a_canoa_cfg_is_needed_not_a_first_start() {
    let setup = Setup::new(Fake::new(true, vec![upstream()]));
    assert_eq!(setup.state().phase, Phase::Needed);
}

#[test]
fn a_home_with_nothing_to_set_up_is_ready_and_writes_nothing() {
    let ground = Fake::new(false, Vec::new());
    let setup = Setup::new(ground.clone());
    let state = setup.state();
    assert_eq!((state.phase, state.needs.len()), (Phase::Ready, 0));
    assert_eq!(ground.held().marks, Marks::default());
}

#[test]
fn a_need_the_person_met_by_hand_is_gone_without_a_screen() {
    let ground = Fake::new(true, vec![upstream()]);
    let setup = Setup::new(ground.clone());
    assert_eq!(setup.state().phase, Phase::Needed);
    ground.held().secrets.insert("corp_pw".to_owned());
    let state = setup.state();
    assert_eq!(state.phase, Phase::Ready);
    assert_eq!(state.needs[0].state, NeedState::Met);
    assert!(state.blocked.is_empty());
}

#[test]
fn a_wrong_secret_does_not_unlock_a_store_and_the_right_one_does() {
    let ground = Fake::new(true, Vec::new());
    ground
        .locked
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .push(Locked {
            name: "work".to_owned(),
            why: Some("locked".to_owned()),
        });
    let setup = Setup::new(ground);
    let state = setup.state();
    assert_eq!(state.needs[0].id, "canoa.unlock.work");
    assert_eq!(state.needs[0].kind, "unlock");
    assert_eq!(state.blocked[0].what, "secrets:work");
    let refused = setup
        .submit("canoa.unlock.work", &json!({"value": "wrong"}))
        .expect_err("refused");
    let Failure::Refused(why) = refused else {
        panic!("{refused:?}")
    };
    assert!(why.contains("wrong secret"), "{why}");
    assert_eq!(setup.state().phase, Phase::Needed);
    let answer = setup
        .submit("canoa.unlock.work", &json!({"value": "right"}))
        .expect("unlocked");
    assert_eq!(answer.result, "unlocked");
    assert_eq!(answer.state.phase, Phase::Ready);
}

#[test]
fn a_need_that_is_not_required_may_be_left_and_a_required_one_may_not() {
    let optional = Need::setting("area", "The area", "ext.proxy.area");
    let ground = Fake::new(true, vec![optional, upstream().required()]);
    let setup = Setup::new(ground.clone());
    let answer = setup.skip("proxy.area").expect("left");
    assert_eq!(answer.result, "skipped");
    let row = &answer.state.needs[0];
    assert_eq!(row.state, NeedState::Skipped);
    assert!(ground.held().marks.skipped.contains("proxy.area"));
    assert_eq!(
        answer.state.phase,
        Phase::Needed,
        "the required one still waits"
    );
    let refused = setup.skip("proxy.upstream_password").expect_err("required");
    assert!(matches!(refused, Failure::Refused(_)), "{refused:?}");
    let missing = setup.skip("proxy.nothing").expect_err("no such need");
    assert!(matches!(missing, Failure::NoNeed(_)), "{missing:?}");
}

#[test]
fn a_setting_is_written_through_the_store_and_an_enforced_path_is_refused_with_its_words() {
    let ground = Fake::new(
        true,
        vec![
            Need::setting("area", "The area", "ext.proxy.area"),
            Need::setting("locked", "Fixed", "enforced.proxy.area"),
        ],
    );
    let setup = Setup::new(ground.clone());
    let empty = setup
        .submit("proxy.area", &json!({"value": "  "}))
        .expect_err("empty");
    assert!(matches!(empty, Failure::Values(_)), "{empty:?}");
    let answer = setup
        .submit("proxy.area", &json!({"value": "north"}))
        .expect("written");
    assert_eq!(answer.result, "written");
    assert_eq!(
        ground.held().written,
        [("ext.proxy.area".to_owned(), json!("north"))]
    );
    let refused = setup
        .submit("proxy.locked", &json!({"value": "x"}))
        .expect_err("enforced");
    let Failure::Refused(why) = refused else {
        panic!("{refused:?}")
    };
    assert!(why.contains("cannot be changed here"), "{why}");
}

#[test]
fn a_sign_in_need_names_the_account_for_the_client_to_sign_in() {
    let ground = Fake::new(
        true,
        vec![Need::sign_in("account", "Sign in to work", "work")],
    );
    let setup = Setup::new(ground.clone());
    let answer = setup
        .submit("proxy.account", &json!({}))
        .expect("pointed to the sign-in");
    assert_eq!(
        (answer.result, answer.account.as_deref()),
        ("sign_in", Some("work"))
    );
    ground.held().signed_in.insert("work".to_owned());
    assert_eq!(setup.state().phase, Phase::Ready);
}

#[test]
fn a_route_need_is_met_when_the_route_is_usable_and_its_action_names_the_route_not_an_account() {
    let ground = Fake::new(
        true,
        vec![Need::route("tunnel", "The office tunnel", "office").blocking("daemon:proxy/proxy")],
    );
    let setup = Setup::new(ground.clone());
    let state = setup.state();
    assert_eq!(state.phase, Phase::Needed);
    assert_eq!(state.needs[0].kind, "route");
    assert_eq!(state.needs[0].target, "office");
    assert_eq!(state.blocked[0].what, "daemon:proxy/proxy");
    let answer = setup
        .submit("proxy.tunnel", &json!({}))
        .expect("pointed to the route's settings");
    assert_eq!(
        (
            answer.result,
            answer.route.as_deref(),
            answer.account.as_deref()
        ),
        ("route", Some("office"), None)
    );
    ground.held().routes.insert("office".to_owned());
    assert_eq!(setup.state().phase, Phase::Ready);
    assert!(setup.state().blocked.is_empty());
}

#[test]
fn the_host_ground_judges_a_route_from_the_configuration_as_it_is_now() {
    use crate::config::Config;
    use crate::network::tests::Dir;
    let dir = Dir::new("ground-route");
    let config = Config::from_str_in(
        "[network.routes.empty]\nprovider = \"manual\"\n\
         [network.routes.fine]\nprovider = \"manual\"\nsettings = { all_proxy = \"p:1\" }\n",
        &dir.0,
    )
    .expect("parses");
    let services = Arc::new(crate::services::HostServices::new(&config, None, None));
    let ground = HostGround::new(services, None, None);
    assert!(ground.route_ready("fine"));
    assert!(ground.route_ready("direct"));
    assert!(!ground.route_ready("empty"));
    assert!(!ground.route_ready("ghost"));
    let need = Need::route("tunnel", "The tunnel", "empty");
    assert!(!ground.held(&need));
}

#[test]
fn a_stopped_daemon_is_blocked_with_the_supervisors_words() {
    let ground = Fake::new(true, vec![upstream()]);
    ground.held().secrets.insert("corp_pw".to_owned());
    ground
        .daemons
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .push((
            "daemon:proxy/proxy".to_owned(),
            "restarting, failure 2: refused".to_owned(),
        ));
    let state = Setup::new(ground).state();
    assert_eq!(state.phase, Phase::Ready);
    assert_eq!(state.blocked.len(), 1);
    assert!(state.blocked[0].why.contains("restarting"));
}

#[test]
fn a_key_without_the_grant_sees_what_a_need_is_called_and_nothing_it_asks_for() {
    let ground = Fake::new(true, vec![upstream()]);
    let state = Setup::new(ground).state();
    let seen = state.redacted();
    let row = seen["needs"][0].as_object().expect("a need");
    let mut keys: Vec<&str> = row.keys().map(String::as_str).collect();
    keys.sort_unstable();
    assert_eq!(keys, ["id", "owner", "owner_title", "state", "title"]);
    assert_eq!(seen["blocked"], json!([]));
    let whole = serde_json::to_value(&state).expect("json");
    assert_eq!(whole["needs"][0]["kind"], "secret");
    assert_eq!(whole["needs"][0]["target"], "corp_pw");
}

/// A fallback so long that only a word from the host can have woken the watch.
const NEVER: Duration = Duration::from_secs(3600);

#[test]
fn the_state_is_told_once_and_again_when_the_host_says_something_moved_without_a_timer() {
    let ground = Fake::new(true, vec![upstream()]);
    let setup = Setup::new(ground.clone());
    let (told, heard) = channel();
    setup.watch(NEVER, move |state| {
        let _ = told.send((state.phase, state.revision.clone()));
    });
    let (phase, first) = heard.recv_timeout(Duration::from_secs(5)).expect("told");
    assert_eq!(phase, Phase::Needed);
    assert!(
        heard.recv_timeout(Duration::from_millis(150)).is_err(),
        "an unchanged state is not told again"
    );
    ground.held().secrets.insert("corp_pw".to_owned());
    super::changed();
    let (phase, second) = heard.recv_timeout(Duration::from_secs(5)).expect("told");
    assert_eq!(phase, Phase::Ready);
    assert_ne!(first, second);
    super::changed();
    assert!(
        heard.recv_timeout(Duration::from_millis(150)).is_err(),
        "a word that moved nothing tells nothing"
    );
}

#[test]
fn an_answer_is_one_telling_and_a_daemon_that_stops_is_another() {
    let ground = Fake::new(true, vec![upstream()]);
    let setup = Setup::new(ground.clone());
    let (told, heard) = channel();
    setup.watch(NEVER, move |state| {
        let _ = told.send(state.clone());
    });
    heard
        .recv_timeout(Duration::from_secs(5))
        .expect("told at once");
    setup
        .submit("proxy.upstream_password", &json!({"value": CANARY}))
        .expect("stored");
    let after = heard.recv_timeout(Duration::from_secs(5)).expect("told");
    assert_eq!(
        after.phase,
        Phase::Ready,
        "the new state comes with the telling"
    );
    assert!(
        heard.recv_timeout(Duration::from_millis(150)).is_err(),
        "one answer, one telling"
    );
    ground
        .daemons
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .push((
            "daemon:proxy/proxy".to_owned(),
            "restarting, failure 1".to_owned(),
        ));
    super::changed();
    let stopped = heard.recv_timeout(Duration::from_secs(5)).expect("told");
    assert_eq!(stopped.blocked.len(), 1);
    assert!(heard.recv_timeout(Duration::from_millis(150)).is_err());
}

#[test]
fn the_parts_of_the_host_say_when_what_the_setup_reads_moves() {
    use canoa::config_store::{Changes, ConfigStore as _, Op, value_of};
    let before = super::generation();
    let dir =
        crate::test_isolation::temp_dir().join(format!("canoa-setup-moves-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("a directory");
    let file = dir.join("canoa.cfg");
    let store = crate::config_store::FileStore::at(&file);
    store
        .change(
            Changes::of(vec![Op::set(["ext", "x", "k"], value_of(&json!("v")))]),
            &crate::reach::host(),
        )
        .expect("written");
    let after_config = super::generation();
    assert!(after_config > before, "canoa.cfg written");
    let _ = std::fs::remove_dir_all(&dir);
}
