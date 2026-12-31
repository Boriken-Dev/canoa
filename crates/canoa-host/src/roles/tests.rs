//! Roles over stand-in accounts: two Claude Code logins whose usage endpoint is a stand-in on loopback, so which member serves, and the
//! move of a session when its turn ends out of usage, run through the real providers' account code with nothing real spent. The harness
//! calls (export, import, send) are [`Hands`] that record what they were given.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "tests name what they use from std"
)]

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use coqui_acp_api::Credentials;
use coqui_acp_history::{Document, LossReport};
use coqui_acp_pool::{Ask, AtTurn, HowEnded, Resume, Switchboard};
use serde_json::{Value, json};

use super::switch::{Hands, Idle, Imported, Mover, NOTICE_META, Switch, TurnEnd};
use super::{Gather, MEMORY, pool_of};
use crate::accounts::Accounts;
use crate::accounts::store::FileStore;
use crate::config::{Config, RoleMember};
use crate::options::limits::Endpoints;
use crate::pools::gather::tests::{Dir, login_of, standin};

const NOW: i64 = 4_000_000_000;

const FILE: &str = "[host.agents.Claude]\nharness = \"claude\"\naccounts = [\"work\", \"work2\"]\n\
    [host.accounts.work]\nkind = \"claude-login\"\nid = \"id-work\"\n\
    [host.accounts.work2]\nkind = \"claude-login\"\nid = \"id-work2\"\n\
    [host.roles.planner]\nresume_prompt = \"\"\nmembers = [\n\
      { agent = \"Claude\", account = \"work\" },\n\
      { agent = \"Claude\", account = \"work2\" },\n\
      { agent = \"Nowhere\" },\n\
    ]\n";

const OUT: fn() -> Value =
    || json!({"five_hour": {"utilization": 100.0, "resets_at": "2099-01-01T05:00:00Z"}});
const ROOM: fn() -> Value =
    || json!({"five_hour": {"utilization": 12.5, "resets_at": "2099-01-01T05:00:00Z"}});

/// What the host was asked to do to a session that moved.
#[derive(Default)]
struct Recorded {
    asked: RefCell<Vec<String>>,
    imported: RefCell<Option<Document>>,
    sent: RefCell<Vec<(String, Vec<Value>)>>,
}

/// Hands that export a fixed history and record the import and the prompt.
struct Fake {
    history: Document,
    recorded: Rc<Recorded>,
}

impl Hands for Fake {
    fn history(&self, from: &RoleMember, session: &str, _cwd: &str) -> Result<Document, String> {
        self.recorded
            .asked
            .borrow_mut()
            .push(format!("export {}:{session}", from.id()));
        Ok(self.history.clone())
    }

    fn import(&self, to: &RoleMember, history: &Document, _cwd: &str) -> Result<Imported, String> {
        self.recorded
            .asked
            .borrow_mut()
            .push(format!("import {}", to.id()));
        *self.recorded.imported.borrow_mut() = Some(history.clone());
        Ok(Imported {
            session: "moved-session".to_owned(),
            replayed: false,
            loss: LossReport::new(),
        })
    }

    fn send(
        &self,
        to: &RoleMember,
        session: &str,
        _cwd: &str,
        prompt: Vec<Value>,
    ) -> Result<String, String> {
        self.recorded
            .sent
            .borrow_mut()
            .push((format!("{}:{session}", to.id()), prompt));
        Ok("end_turn".to_owned())
    }
}

#[test]
fn a_limit_a_program_words_its_own_way_is_not_carried() {
    let recorded = Rc::new(Recorded::default());
    let hands = Fake {
        history: history("You've hit your limit."),
        recorded: Rc::clone(&recorded),
    };
    let member = RoleMember::default();
    super::switch::convert(
        &hands,
        (&member, &member),
        ("s", "."),
        &["usage limit"],
        (Some(true), None),
    )
    .map_err(|unconverted| unconverted.why)
    .expect("converted");
    let carried = recorded.imported.borrow();
    let carried = carried.as_ref().expect("imported").to_string();
    let carried = carried.expect("written");
    assert!(!carried.contains("hit your limit"), "{carried}");
}

/// The history of a session whose last turn a limit ended, with a notice of the host's in it.
fn history(limit: &str) -> Document {
    history_ended(
        limit,
        r#"{"method":"history/turn_end","params":{"error":"limit","stopReason":"error"}}"#,
    )
}

/// The same, whose last turn closes with the line `end`.
fn history_ended(limit: &str, end: &str) -> Document {
    let notice = format!("{{\"example\":true,\"{NOTICE_META}\":true}}");
    let lines = [
        r#"{"format":"coqui-acp-history","version":1,"id":"5f0f6d6e-3f3c-4f1a-8a52-1c1e6f0b9a77","origin":{"harness":"claude"}}"#.to_owned(),
        r#"{"method":"session/prompt","params":{"prompt":[{"text":"first question","type":"text"}]}}"#.to_owned(),
        r#"{"method":"session/update","params":{"update":{"content":{"text":"first answer","type":"text"},"sessionUpdate":"agent_message_chunk"}}}"#.to_owned(),
        r#"{"method":"history/turn_end","params":{"stopReason":"end_turn"}}"#.to_owned(),
        format!(r#"{{"method":"session/update","params":{{"update":{{"content":{{"text":"planner moved","type":"text"}},"sessionUpdate":"agent_message_chunk","_meta":{notice}}}}}}}"#),
        r#"{"method":"session/prompt","params":{"prompt":[{"text":"fix the build","type":"text"}]}}"#.to_owned(),
        r#"{"method":"session/update","params":{"update":{"content":{"text":"Looking at the build.","type":"text"},"sessionUpdate":"agent_message_chunk"}}}"#.to_owned(),
        r#"{"method":"session/update","params":{"update":{"kind":"read","sessionUpdate":"tool_call","status":"pending","title":"Read a","toolCallId":"t1"}}}"#.to_owned(),
        r#"{"method":"session/update","params":{"update":{"sessionUpdate":"tool_call_update","status":"completed","toolCallId":"t1"}}}"#.to_owned(),
        format!(r#"{{"method":"session/update","params":{{"update":{{"content":{{"text":"{limit}","type":"text"}},"sessionUpdate":"agent_message_chunk"}}}}}}"#),
        end.to_owned(),
    ];
    format!("{}\n", lines.join("\n"))
        .parse()
        .expect("a history")
}

struct World {
    _dir: Dir,
    config: Config,
    store: Arc<Accounts>,
    endpoints: Endpoints,
}

/// The two accounts as the stand-in usage endpoint reports them.
fn world(work: Value, work2: Value) -> World {
    world_in(FILE, work, work2)
}

/// The same, over the file `file`.
fn world_in(file: &str, work: Value, work2: Value) -> World {
    let dir = Dir::new();
    let root = dir.0.join("accounts");
    let store = Accounts::with_store(root.clone(), Box::new(FileStore::new(root))).expect("opens");
    for (id, token) in [("id-work", "tok-work"), ("id-work2", "tok-work2")] {
        store
            .store_login(
                id,
                &Credentials::from_iter([("credentials_file", login_of(token))]),
                None,
            )
            .expect("stored");
    }
    let address = standin(vec![("tok-work", work), ("tok-work2", work2)]);
    World {
        _dir: dir,
        config: Config::from_str_in(file, std::path::Path::new("")).expect("parses"),
        store,
        endpoints: Endpoints::default().with("claude", address),
    }
}

#[test]
fn a_role_serves_its_first_member_with_usage_left_and_says_why_it_left_the_others() {
    crate::pools::gather::forget_reports();
    let world = world(OUT(), ROOM());
    let role = &world.config.roles["planner"];
    let pool = pool_of(&world.config, "planner", role);
    let gather = Gather::new(&world.config, &world.store, &world.endpoints, role);
    let starter = Mover::new(&Idle, "", &[]);
    let board = Switchboard::new(&pool, &*MEMORY, &gather, &starter).usage(&gather);
    let chosen = board
        .resolve(&coqui_acp_pool::Ask::new(NOW))
        .expect("a member has room");
    assert_eq!(chosen.member, "Claude/work2///", "{chosen:?}");
    assert_eq!(chosen.why, coqui_acp_pool::Why::Start);
    assert!(chosen.usage_known, "the account's usage was reported");
    let skipped: Vec<(&str, String)> = chosen
        .skipped
        .iter()
        .map(|each| (each.member.as_str(), each.reason.text()))
        .collect();
    assert_eq!(skipped[0].0, "Claude/work///");
    assert!(skipped[0].1.contains("is used up"), "{skipped:?}");
    // An agent the file names and the host does not have is a member that cannot serve, said by name, and no more.
    assert_eq!(
        skipped[1],
        ("Nowhere////", "no agent called Nowhere".to_owned())
    );
    // With room on both, the first serves: the strategy is the listed order.
    crate::pools::gather::forget_reports();
    let world = self::world(ROOM(), ROOM());
    let role = &world.config.roles["planner"];
    let gather = Gather::new(&world.config, &world.store, &world.endpoints, role);
    let board = Switchboard::new(&pool, &*MEMORY, &gather, &starter).usage(&gather);
    assert_eq!(
        board
            .resolve(&coqui_acp_pool::Ask::new(NOW))
            .expect("room")
            .member,
        "Claude/work///"
    );
}

#[test]
fn a_listing_that_stops_waiting_goes_by_a_login_s_last_reading() {
    crate::pools::gather::forget_reports();
    let world = world(ROOM(), ROOM());
    let role = &world.config.roles["planner"];
    let pool = pool_of(&world.config, "planner", role);
    let gather = Gather::new(&world.config, &world.store, &world.endpoints, role);
    let dir = Dir::new();
    let book = crate::run::seats::SeatBook::open(&dir.0.join("runs"), "host", None)
        .expect("the runs' database opens");
    let now = crate::usage_splice::unix_now();
    let mut report = coqui_acp_api::UsageReport::new();
    report.supported = true;
    book.record_reading(&gather.login(&pool.members[0].payload), Ok(&report));
    let out = |at: usize| {
        crate::run::readings::through(&book, || gather.standing(&pool.members[at], &Ask::new(now)))
            .unavailable
    };
    // Neither login has answered.
    crate::run::readings::through(&book, || {
        for member in &pool.members[..2] {
            gather.go_by_last_reading(member, now);
        }
    });
    assert_eq!(out(0), None, "it was read before");
    assert_eq!(out(1).as_deref(), Some(super::NOT_READ), "it never was");
}

#[test]
fn a_member_whose_account_a_spending_limit_stops_is_held_out_with_the_limit_as_its_reason() {
    use crate::limits::{Limits, Table};
    use crate::usage_log::{Turn, UsageLog};
    crate::pools::gather::forget_reports();
    let file = format!(
        "{FILE}[host.usage.limits.cap]\naccount = \"work\"\ntokens = 1000\nwindow = \"day\"\nstop_permille = 1000\n"
    );
    let world = world_in(&file, ROOM(), ROOM());
    let now = crate::usage_splice::unix_now();
    let dir = world._dir.0.join("usage");
    let log = Arc::new(UsageLog::open(dir.clone(), 400, now));
    let db = crate::host_db::HostDb::open(Some(&dir)).expect("the state database");
    let limits = Limits::open(&log, Some(db), Table::of(&world.config), Box::new(|| None));
    let role = &world.config.roles["planner"];
    let pool = pool_of(&world.config, "planner", role);
    let starter = Mover::new(&Idle, "", &[]);
    let pick = |held: Option<Arc<Limits>>| {
        crate::pools::gather::forget_reports();
        let gather =
            Gather::new(&world.config, &world.store, &world.endpoints, role).limited_by(held);
        let board = Switchboard::new(&pool, &*MEMORY, &gather, &starter)
            .usage(&gather)
            .holds(&gather);
        board
            .resolve(&coqui_acp_pool::Ask::new(now))
            .expect("a member has room")
    };
    // Under its stop the first account still serves: nothing was spent.
    assert_eq!(pick(Some(Arc::clone(&limits))).member, "Claude/work///");
    let mut spent = coqui_acp_api::Spend::new("s-1");
    spent.input = 1500;
    log.record(
        &Turn {
            account: "id-work",
            harness: "claude",
            session: "s-1",
            parent: None,
            model: None,
            profile: None,
            role: None,
        },
        &spent,
        now,
    );
    let chosen = pick(Some(limits));
    assert_eq!(chosen.member, "Claude/work2///", "{chosen:?}");
    let held = &chosen.skipped[0];
    assert_eq!(held.member, "Claude/work///");
    assert!(
        matches!(held.reason, coqui_acp_pool::Reason::Held { .. }),
        "{held:?}"
    );
    assert!(held.reason.text().contains("Limit cap stopped"), "{held:?}");
    assert!(held.reason.until().is_some_and(|at| at > now), "{held:?}");
    // A host with no limits holds nothing.
    assert_eq!(pick(None).member, "Claude/work///");
}

#[test]
fn a_member_that_ran_out_where_the_pool_did_not_see_is_left_out_until_its_limit_lifts() {
    crate::pools::gather::forget_reports();
    let world = world(ROOM(), ROOM());
    let role = &world.config.roles["planner"];
    let pool = pool_of(&world.config, "planner", role);
    let starter = Mover::new(&Idle, "", &[]);
    let hub = super::Hub::new();
    let pick = |at: i64| {
        crate::pools::gather::forget_reports();
        let gather = Gather::new(&world.config, &world.store, &world.endpoints, role)
            .watched_by(Some(Arc::clone(&hub)));
        let board = Switchboard::new(&pool, &*MEMORY, &gather, &starter).usage(&gather);
        board
            .resolve(&coqui_acp_pool::Ask::new(at))
            .expect("a member has room")
    };
    assert_eq!(pick(NOW).member, "Claude/work///");
    hub.note_limit("Claude/work///", Some(NOW + 100), NOW);
    let chosen = pick(NOW);
    assert_eq!(chosen.member, "Claude/work2///");
    assert_eq!(chosen.skipped[0].reason.until(), Some(NOW + 100));
    // Once the limit lifted it serves again.
    assert_eq!(pick(NOW + 200).member, "Claude/work///");
    // A limit that said no time holds for a quarter of an hour, and no longer.
    hub.note_limit("Claude/work///", None, NOW);
    assert_eq!(pick(NOW + 899).member, "Claude/work2///");
    assert_eq!(pick(NOW + 901).member, "Claude/work///");
}

#[test]
fn a_limit_only_this_process_heard_lifts_once_a_later_reading_shows_room() {
    crate::pools::gather::forget_reports();
    let world = world(ROOM(), ROOM());
    let role = &world.config.roles["planner"];
    let pool = pool_of(&world.config, "planner", role);
    let starter = Mover::new(&Idle, "", &[]);
    let hub = super::Hub::new();
    let now = crate::usage_splice::unix_now();
    let pick = || {
        let gather = Gather::new(&world.config, &world.store, &world.endpoints, role)
            .watched_by(Some(Arc::clone(&hub)));
        Switchboard::new(&pool, &*MEMORY, &gather, &starter)
            .usage(&gather)
            .resolve(&coqui_acp_pool::Ask::new(now))
            .expect("a member has room")
            .member
    };
    // Heard after what the reading says: it holds. Heard before it: the room it shows is news.
    hub.note_limit("Claude/work///", Some(now + 7200), now + 3600);
    assert_eq!(pick(), "Claude/work2///");
    hub.note_limit("Claude/work///", Some(now + 7200), now - 60);
    assert_eq!(pick(), "Claude/work///");
}

#[test]
fn a_session_whose_turn_a_limit_ended_moves_to_the_next_member_cleaned_and_goes_on_by_itself() {
    crate::pools::gather::forget_reports();
    let world = world(OUT(), ROOM());
    let recorded = Rc::new(Recorded::default());
    let hands = Fake {
        history: history("You have hit your usage limit. Please wait for it to reset."),
        recorded: Rc::clone(&recorded),
    };
    let role = &world.config.roles["planner"];
    let switch = Switch {
        config: &world.config,
        accounts: &world.store,
        endpoints: &world.endpoints,
        hands: &hands,
        hold: None,
        landed: None,
        limits: None,
        hub: None,
    };
    let (answer, carried) = {
        switch.ended(
            ("planner", role),
            &TurnEnd {
                session: "s-1",
                cwd: "/work",
                member: "Claude/work///",
                how: HowEnded::Limit { until: None },
                now: NOW,
                model: None,
                report: None,
                record: coqui_acp_history::TurnRecord::new(NOW),
            },
        )
    };
    let AtTurn::Moved(moved) = answer else {
        panic!("the session should have moved: {answer:?}");
    };
    assert_eq!(moved.from, "Claude/work///");
    assert_eq!(moved.chosen.member, "Claude/work2///");
    assert!(
        moved.chosen.same_group,
        "another account of the same harness"
    );
    assert_eq!(carried.as_deref(), Some("moved-session"));
    assert_eq!(
        *recorded.asked.borrow(),
        ["export Claude/work///:s-1", "import Claude/work2///"]
    );
    // The carried session lost the failed turn's end, the limit's words and the host's own notice, and kept the work.
    let imported = recorded.imported.borrow().clone().expect("imported");
    let text = imported.to_string().expect("written");
    assert!(!text.contains("usage limit"), "{text}");
    assert!(!text.contains("planner moved"), "{text}");
    assert!(!text.contains("\"stopReason\":\"error\""), "{text}");
    assert!(text.contains("Looking at the build."), "{text}");
    assert!(text.contains("first answer"), "{text}");
    // The next agent is told one line, to the session the import made, and nothing else.
    let sent = recorded.sent.borrow();
    assert_eq!(sent.len(), 1, "{sent:?}");
    assert_eq!(sent[0].0, "Claude/work2///:moved-session");
    assert_eq!(
        sent[0].1,
        [json!({"type": "text", "text": crate::roles::switch::CONTINUE})]
    );
    assert!(matches!(moved.resume, Resume::Continue(_)));
}

#[test]
fn a_turn_that_ended_for_another_reason_or_ended_well_with_usage_left_moves_nothing() {
    crate::pools::gather::forget_reports();
    let world = world(ROOM(), ROOM());
    let recorded = Rc::new(Recorded::default());
    let hands = Fake {
        history: history("anything"),
        recorded: Rc::clone(&recorded),
    };
    let role = &world.config.roles["planner"];
    let switch = Switch {
        config: &world.config,
        accounts: &world.store,
        endpoints: &world.endpoints,
        hands: &hands,
        hold: None,
        landed: None,
        limits: None,
        hub: None,
    };
    for how in [HowEnded::Other, HowEnded::Finished] {
        let (answer, carried) = switch.ended(
            ("planner", role),
            &TurnEnd {
                session: "s-1",
                cwd: "/work",
                member: "Claude/work///",
                how,
                now: NOW,
                model: None,
                report: None,
                record: coqui_acp_history::TurnRecord::new(NOW),
            },
        );
        assert_eq!(answer, AtTurn::Stayed, "{how:?}");
        assert!(carried.is_none());
    }
    assert!(recorded.asked.borrow().is_empty(), "nothing was exported");
}

mod hub {
    use std::sync::Mutex;

    use coqui_acp_history::Document;

    use super::*;
    use crate::delegate::{ChildContext, Principal, Source};
    use crate::history::Store;
    use crate::local::Link;
    use crate::roles::hub::{Backing, Binding, Hub};
    use crate::serve::LocalError;
    use crate::usage_splice::TurnEnded;

    /// Two accounts of one key each, which report no usage, so nothing is read from anywhere.
    const FILE: &str = "[host.agents.Claude]\nharness = \"claude\"\naccounts = [\"one\", \"two\"]\n\
        [host.accounts.one]\nkind = \"anthropic-api-key\"\nid = \"id-one\"\n\
        [host.accounts.two]\nkind = \"anthropic-api-key\"\nid = \"id-two\"\n\
        [host.roles.planner]\nmembers = [\n\
          { agent = \"Claude\", account = \"one\" },\n\
          { agent = \"Claude\", account = \"two\" },\n\
        ]\n";

    struct Opener;

    impl crate::delegate::Host for Opener {
        fn sources(&self) -> Vec<Source> {
            Vec::new()
        }

        fn may_use(&self, _who: &Principal, _source: &str) -> bool {
            false
        }

        fn kind(&self, _source: &str) -> Option<String> {
            None
        }

        fn open(&self, _source: &str, _context: ChildContext) -> Result<Link, LocalError> {
            Err(LocalError::NoEntry)
        }

        fn prover(
            &self,
            _peer: &coqui_peer_webcrypto::PeerId,
        ) -> Result<cabuya::auth::Proof, String> {
            Err("no peer".to_owned())
        }
    }

    #[derive(Default)]
    struct Told {
        asked: Mutex<Vec<String>>,
        sent: Mutex<Vec<(String, Vec<Value>)>>,
    }

    struct Hands {
        history: Document,
        told: Arc<Told>,
    }

    impl super::Hands for Hands {
        fn history(
            &self,
            from: &RoleMember,
            session: &str,
            _cwd: &str,
        ) -> Result<Document, String> {
            self.told
                .asked
                .lock()
                .expect("told")
                .push(format!("export {}:{session}", from.id()));
            Ok(self.history.clone())
        }

        fn import(&self, to: &RoleMember, _h: &Document, _cwd: &str) -> Result<Imported, String> {
            self.told
                .asked
                .lock()
                .expect("told")
                .push(format!("import {}", to.id()));
            Ok(Imported {
                session: "moved-session".to_owned(),
                replayed: false,
                loss: LossReport::new(),
            })
        }

        fn send(
            &self,
            to: &RoleMember,
            session: &str,
            _cwd: &str,
            prompt: Vec<Value>,
        ) -> Result<String, String> {
            self.told
                .sent
                .lock()
                .expect("told")
                .push((format!("{}:{session}", to.id()), prompt));
            Ok("end_turn".to_owned())
        }
    }

    /// A role whose second member runs another harness, and which waits for the person before a move to it.
    const ASKING: &str = "[host.agents.Claude]\nharness = \"claude\"\naccounts = [\"one\"]\n\
        [host.accounts.one]\nkind = \"anthropic-api-key\"\nid = \"id-one\"\n\
        [host.agents.Codex]\nharness = \"codex\"\naccounts = [\"keyed\"]\n\
        [host.accounts.keyed]\nkind = \"openai-api-key\"\nid = \"id-keyed\"\n\
        [host.roles.planner]\nhandover = \"ask\"\nmembers = [\n\
          { agent = \"Claude\", account = \"one\" },\n\
          { agent = \"Codex\", account = \"keyed\" },\n\
        ]\n";

    /// The same, with both members on one harness: it never waits.
    const ASKING_WITHIN: &str = "[host.agents.Claude]\nharness = \"claude\"\naccounts = [\"one\", \"two\"]\n\
        [host.accounts.one]\nkind = \"anthropic-api-key\"\nid = \"id-one\"\n\
        [host.accounts.two]\nkind = \"anthropic-api-key\"\nid = \"id-two\"\n\
        [host.roles.planner]\nhandover = \"ask\"\nmembers = [\n\
          { agent = \"Claude\", account = \"one\" },\n\
          { agent = \"Claude\", account = \"two\" },\n\
        ]\n";

    struct Backed {
        store: Arc<Accounts>,
        history: Arc<Store>,
        told: Arc<Told>,
        file: &'static str,
        carried: Document,
    }

    impl Backing for Backed {
        fn config(&self) -> Result<Config, String> {
            Config::from_str_in(self.file, std::path::Path::new(""))
                .map_err(|error| error.to_string())
        }

        fn accounts(&self, _config: &Config) -> Result<Arc<Accounts>, String> {
            Ok(Arc::clone(&self.store))
        }

        fn hands(
            &self,
            _opener: Arc<dyn crate::delegate::Host>,
        ) -> Arc<dyn super::Hands + Send + Sync> {
            Arc::new(Hands {
                history: self.carried.clone(),
                told: Arc::clone(&self.told),
            })
        }

        fn store(&self) -> Option<Arc<Store>> {
            Some(Arc::clone(&self.history))
        }
    }

    #[test]
    fn a_move_says_when_the_limit_s_words_stayed_in_the_carried_history() {
        // A turn that closed as any other, with a limit's message the phrases do not name: nothing says which words are the limit's.
        let quiet = history_ended(
            "Not today, come back later.",
            r#"{"method":"history/turn_end","params":{"stopReason":"end_turn"}}"#,
        );
        let (hub, _told, _history, _dir) = ready_saying(FILE, quiet);
        let watching = hub.watch();
        // The turn's error read as a limit, but the recorded words name none of the phrases, so none could be removed.
        let turn = ended(true, "You have hit your usage limit.");
        let answer = hub.run("Claude", &turn).expect("a bound session");
        assert!(matches!(answer, AtTurn::Moved(_)), "{answer:?}");
        let moved = told_of(&watching, "roles/moved").expect("the link is told");
        let losses = moved["params"]["losses"].as_array().expect("losses");
        assert!(
            losses.iter().any(|loss| loss["kind"] == "limit_text_left"),
            "{losses:?}"
        );
        // A history the cleaner recognised says nothing of the kind.
        let (hub, _told, _history, _dir) = ready();
        let watching = hub.watch();
        hub.run("Claude", &ended(true, "You have hit your usage limit."))
            .expect("a bound session");
        let moved = told_of(&watching, "roles/moved").expect("the link is told");
        assert!(
            moved["params"]["losses"]
                .as_array()
                .expect("losses")
                .iter()
                .all(|loss| loss["kind"] != "limit_text_left"),
            "{moved}"
        );
    }

    #[test]
    fn the_member_a_session_left_is_out_for_the_next_one_and_the_session_is_known_by_its_role() {
        use crate::usage_splice::Ends as _;
        let (hub, _told, _history, _dir) = ready();
        let now = crate::usage_splice::unix_now();
        assert_eq!(hub.role_of("Claude", "s-1").as_deref(), Some("planner"));
        assert_eq!(hub.role_of("Claude", "elsewhere"), None);
        assert_eq!(hub.hit("Claude/one///", now), None);
        hub.run("Claude", &ended(true, "You have hit your usage limit."))
            .expect("a bound session");
        // No time was said: the member stays out for a while, not for good.
        let until = hub.hit("Claude/one///", now).expect("held").until;
        assert!(until > now && until <= now + 15 * 60 + 5, "{until}");
        assert_eq!(hub.hit("Claude/two///", now), None);
    }

    fn ready() -> (Arc<Hub>, Arc<Told>, Arc<Store>, Dir) {
        ready_with(FILE)
    }

    fn ready_with(file: &'static str) -> (Arc<Hub>, Arc<Told>, Arc<Store>, Dir) {
        ready_saying(file, self::history("You have hit your usage limit."))
    }

    /// The same, over the recorded session `carried`.
    fn ready_saying(
        file: &'static str,
        carried: Document,
    ) -> (Arc<Hub>, Arc<Told>, Arc<Store>, Dir) {
        let dir = Dir::new();
        let root = dir.0.join("accounts");
        let store =
            Accounts::with_store(root.clone(), Box::new(FileStore::new(root))).expect("opens");
        let history = Arc::new(Store::open(
            Some(dir.0.join("history")),
            crate::config::HistoryConfig::default(),
        ));
        let told = Arc::new(Told::default());
        let hub = Hub::new();
        hub.attach(Arc::new(Backed {
            store,
            history: Arc::clone(&history),
            told: Arc::clone(&told),
            file,
            carried: carried.clone(),
        }));
        hub.opener(Arc::new(Opener));
        // The session as the host recorded it: two turns, the second one a limit ended.
        history.seed("Claude", "s-1", &carried).expect("seeded");
        hub.bind(
            "Claude",
            "s-1",
            Binding {
                role: "planner".to_owned(),
                member: "Claude/one///".to_owned(),
                cwd: "/work".to_owned(),
                moved_from: None,
            },
        );
        (hub, told, history, dir)
    }

    fn ended(failed: bool, said: &str) -> TurnEnded {
        TurnEnded {
            session: "s-1".to_owned(),
            failed,
            stop: Some(if failed { "error" } else { "end_turn" }.to_owned()),
            said: said.to_owned(),
            input: Some(120),
            output: Some(45),
            ..TurnEnded::default()
        }
    }

    #[test]
    fn a_bound_session_whose_turn_a_limit_ended_moves_by_itself_and_keeps_both_turns_properties() {
        let (hub, told, history, _dir) = ready();
        let answer = hub
            .run("Claude", &ended(true, "You have hit your usage limit."))
            .expect("a bound session");
        assert!(matches!(answer, AtTurn::Moved(_)), "{answer:?}");
        assert_eq!(
            *told.asked.lock().expect("told"),
            ["export Claude/one///:s-1", "import Claude/two///"]
        );
        let sent = told.sent.lock().expect("told");
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].0, "Claude/two///:moved-session");
        // The session is the other member's now, under the id the import made, and says where it came from.
        assert!(hub.binding("Claude", "s-1").is_none());
        let now = hub.binding("Claude", "moved-session").expect("rebound");
        assert_eq!(now.member, "Claude/two///");
        assert_eq!(now.moved_from.as_deref(), Some("Claude/one///"));
        let moves = hub.moves_of("Claude", "s-1");
        assert_eq!(moves.len(), 1);
        assert_eq!(
            moves[0].to_session,
            ("Claude".to_owned(), "moved-session".to_owned())
        );
        // The turn the limit ended is recorded under the member it ran on, with what it used and that it moved on.
        let turns = history.served("Claude", "s-1").expect("read");
        assert_eq!(turns.len(), 1, "{turns:?}");
        assert_eq!(turns[0]["no"], 2);
        assert_eq!(turns[0]["role"], "planner");
        assert_eq!(turns[0]["member"], "Claude/one///");
        assert_eq!(turns[0]["limited"], true);
        assert_eq!(turns[0]["moved_on"], true);
    }

    #[test]
    fn a_failed_turn_that_says_why_moves_no_session_for_the_limit_words_in_it() {
        let (hub, told, _history, _dir) = ready();
        let mut failed = ended(true, "You've hit your usage limit");
        failed.failure = Some(coqui_acp_api::TurnFailure::new(
            "You've hit your usage limit",
        ));
        hub.run("Claude", &failed);
        assert!(told.asked.lock().expect("told").is_empty());
        assert_eq!(
            hub.hit("Claude/one///", crate::usage_splice::unix_now()),
            None
        );
    }

    #[test]
    fn a_turn_that_used_the_allowance_up_holds_its_member_and_a_later_good_turn_lets_it_go() {
        let (hub, _told, _history, _dir) = ready();
        let now = crate::usage_splice::unix_now();
        let mut spent = ended(false, "all done");
        spent.exhausted = true;
        hub.run("Claude", &spent);
        assert!(
            hub.hit("Claude/one///", now).is_some(),
            "the member that used its allowance up is out for the next choice"
        );
        // A turn that ends well on that member, with allowance left, lets it go.
        let (hub, _told, _history, _dir) = ready();
        hub.note_limit("Claude/one///", None, now);
        hub.run("Claude", &ended(false, "all done"));
        assert_eq!(hub.hit("Claude/one///", now), None);
    }

    /// The member of `planner` in `file` a new session is given now, as the hub's own picks read it.
    fn serving(hub: &Arc<Hub>, file: &str, dir: &Dir) -> String {
        let config = Config::from_str_in(file, std::path::Path::new("")).expect("parses");
        let root = dir.0.join("accounts");
        let store =
            Accounts::with_store(root.clone(), Box::new(FileStore::new(root))).expect("opens");
        let role = &config.roles["planner"];
        let endpoints = Endpoints::default();
        let gather =
            Gather::new(&config, &store, &endpoints, role).watched_by(Some(Arc::clone(hub)));
        let starter = Mover::new(&Idle, "", &[]);
        Switchboard::new(
            &pool_of(&config, "planner", role),
            &coqui_acp_pool::SharedMemory::new(),
            &gather,
            &starter,
        )
        .usage(&gather)
        .resolve(&coqui_acp_pool::Ask::new(crate::usage_splice::unix_now()))
        .expect("a member has room")
        .member
    }

    /// A report of one window, 40 of 100 used.
    fn with_room() -> coqui_acp_api::UsageReport {
        let mut bucket = coqui_acp_api::Bucket::new("week");
        bucket.used = Some(40);
        bucket.limit = Some(100);
        bucket.observed_at = crate::usage_splice::unix_now();
        let mut report = coqui_acp_api::UsageReport::new();
        report.supported = true;
        report.buckets.push(bucket);
        report
    }

    #[test]
    fn a_session_s_limit_is_kept_for_the_home_and_a_later_reading_with_room_lifts_it_at_once() {
        let (hub, _told, _history, dir) = ready();
        let book = crate::run::seats::SeatBook::open(&dir.0.join("runs"), "host", None)
            .expect("the runs' database opens");
        hub.keeps(Arc::clone(&book));
        let now = crate::usage_splice::unix_now();
        let limited = |login: &str| book.limited_until(login, None, now).is_some();
        let mut spent = ended(false, "all done");
        spent.exhausted = true;
        hub.run("Claude", &spent);
        assert!(limited("one"), "every process of the home reads it");
        assert_eq!(hub.hit("Claude/one///", now), None);
        assert_eq!(serving(&hub, FILE, &dir), "Claude/two///");
        // A reading made since that shows room lifts it at once, long before its time.
        std::thread::sleep(std::time::Duration::from_millis(20));
        book.record_reading("one", Ok(&with_room()));
        assert_eq!(serving(&hub, FILE, &dir), "Claude/one///");
    }

    #[test]
    fn a_session_s_turn_that_ends_well_lifts_the_limit_kept_for_its_login() {
        let (hub, _told, _history, dir) = ready();
        let book = crate::run::seats::SeatBook::open(&dir.0.join("runs"), "host", None)
            .expect("the runs' database opens");
        hub.keeps(Arc::clone(&book));
        let now = crate::usage_splice::unix_now();
        assert!(book.note_limit("one", None, now + 600));
        assert!(book.note_limit("two", None, now + 600));
        hub.run("Claude", &ended(false, "all done"));
        assert_eq!(book.limited_until("one", None, now), None);
        assert_eq!(book.limited_until("two", None, now), Some(now + 600));
    }

    const POOLED: &str = "[host.agents.Claude]\nharness = \"claude\"\naccounts = [\"both\", \"one\", \"two\"]\n\
        [host.accounts.one]\nkind = \"anthropic-api-key\"\nid = \"id-one\"\n\
        [host.accounts.two]\nkind = \"anthropic-api-key\"\nid = \"id-two\"\n\
        [host.pools.both]\nstandard = \"anthropic-api\"\naccounts = [\"one\", \"two\"]\n\
        [host.roles.planner]\nmembers = [{ agent = \"Claude\", account = \"both\" }]\n";

    #[test]
    fn a_session_on_a_pool_leaves_out_the_account_that_served_it() {
        let (hub, _told, _history, dir) = ready_with(POOLED);
        let book = crate::run::seats::SeatBook::open(&dir.0.join("runs"), "host", None)
            .expect("the runs' database opens");
        hub.keeps(Arc::clone(&book));
        hub.bind(
            "Claude",
            "s-1",
            Binding {
                role: "planner".to_owned(),
                member: "Claude/both///".to_owned(),
                cwd: "/work".to_owned(),
                moved_from: None,
            },
        );
        let mut turn = ended(true, "You have hit your usage limit.");
        turn.account = Some("id-two".to_owned());
        hub.run("Claude", &turn);
        let now = crate::usage_splice::unix_now();
        assert!(book.limited_until("two", None, now).is_some());
        assert_eq!(book.limited_until("one", None, now), None);
    }

    #[test]
    fn a_turn_that_ended_well_moves_nothing_and_is_recorded_under_the_member_that_ran_it() {
        let (hub, told, history, _dir) = ready();
        let answer = hub.run("Claude", &ended(false, "all done"));
        assert!(answer.is_none(), "{answer:?}");
        assert!(told.asked.lock().expect("told").is_empty());
        assert!(hub.binding("Claude", "s-1").is_some());
        let turns = history.served("Claude", "s-1").expect("read");
        assert_eq!(turns[0]["member"], "Claude/one///");
        assert_eq!(turns[0]["why"], "kept");
        assert_eq!(turns[0]["limited"], false);
    }

    #[test]
    fn a_session_no_role_serves_is_left_alone() {
        let (hub, told, _history, _dir) = ready();
        assert!(hub.unbind("Claude", "s-1"));
        assert!(
            hub.run("Claude", &ended(true, "You have hit your usage limit."))
                .is_none()
        );
        assert!(told.asked.lock().expect("told").is_empty());
    }

    fn reported(hit: &coqui_acp_api::LimitHit) -> Value {
        json!({ coqui_acp_api::LIMIT_META_KEY: serde_json::to_value(hit).expect("a hit is JSON") })
    }

    #[test]
    fn a_limit_the_agent_says_no_other_member_helps_with_leaves_the_session_on_its_member() {
        let (hub, told, history, _dir) = ready();
        // The agent's own words name no allowance, so only what it reported says this is a limit, and that it follows the work.
        let mut turn = ended(false, "The session's budget is used up.");
        turn.refused = true;
        turn.stop = Some("refusal".to_owned());
        turn.meta = Some(reported(
            &coqui_acp_api::LimitHit::new(1).continuable(false),
        ));
        let answer = hub.run("Claude", &turn).expect("a bound session");
        assert!(matches!(answer, AtTurn::NotContinuable(_)), "{answer:?}");
        let now = crate::usage_splice::unix_now();
        assert_eq!(hub.hit("Claude/one///", now), None, "others may use it");
        assert!(told.asked.lock().expect("told").is_empty());
        assert!(hub.binding("Claude", "s-1").is_some());
        let turns = history.served("Claude", "s-1").expect("read");
        assert_eq!(turns[0]["limited"], true, "{turns:?}");
        assert_eq!(turns[0]["moved_on"], false, "{turns:?}");
        // The same turn of a limit that follows the member moves, though its words name nothing either.
        let mut again = turn.clone();
        again.meta = Some(reported(&coqui_acp_api::LimitHit::new(1)));
        let answer = hub.run("Claude", &again).expect("a bound session");
        assert!(matches!(answer, AtTurn::Moved(_)), "{answer:?}");
    }

    /// Runs the turn on a thread, since a move that waits for the person does not return.
    fn running(hub: &Arc<Hub>) -> std::thread::JoinHandle<Option<AtTurn>> {
        let hub = Arc::clone(hub);
        std::thread::spawn(move || {
            hub.run("Claude", &ended(true, "You have hit your usage limit."))
        })
    }

    fn told_of(watching: &std::sync::mpsc::Receiver<Value>, method: &str) -> Option<Value> {
        told_within(watching, method, 30)
    }

    fn told_within(
        watching: &std::sync::mpsc::Receiver<Value>,
        method: &str,
        seconds: u64,
    ) -> Option<Value> {
        let until = std::time::Instant::now() + std::time::Duration::from_secs(seconds);
        while std::time::Instant::now() < until {
            if let Ok(note) = watching.recv_timeout(std::time::Duration::from_millis(100))
                && note["method"] == method
            {
                return Some(note);
            }
        }
        None
    }

    #[test]
    fn a_move_to_another_harness_waits_for_the_persons_yes_and_tells_the_link_when_it_is_made() {
        let (hub, told, _history, _dir) = ready_with(ASKING);
        let watching = hub.watch();
        let turn = running(&hub);
        let waiting = told_of(&watching, "roles/ask").expect("the link is told a move waits");
        assert_eq!(waiting["params"]["role"], "planner");
        assert_eq!(waiting["params"]["session"], "s-1");
        assert_eq!(
            waiting["params"]["from"],
            json!({"entry": "Claude", "session": "s-1"})
        );
        assert_eq!(
            waiting["params"]["to"],
            json!({"entry": "Codex", "account": "keyed"})
        );
        assert!(
            waiting["params"]["reason"]
                .as_str()
                .is_some_and(|why| why.contains("out of usage"))
        );
        // Nothing was exported, imported or sent while it waits, and no one is told it moved.
        assert!(!turn.is_finished());
        assert!(told.asked.lock().expect("told").is_empty());
        assert!(!hub.go(None, "another-session"));
        assert!(hub.go(None, "s-1"));
        let answer = turn.join().expect("the move ends").expect("a session");
        assert!(matches!(answer, AtTurn::Moved(_)), "{answer:?}");
        assert_eq!(
            *told.asked.lock().expect("told"),
            ["export Claude/one///:s-1", "import Codex/keyed///"]
        );
        let moved = told_of(&watching, "roles/moved").expect("the link is told it moved");
        assert_eq!(
            moved["params"],
            json!({"role": "planner",
                "from": {"entry": "Claude", "session": "s-1"},
                "to": {"entry": "Codex", "session": "moved-session"},
                "member": {"entry": "Codex", "account": "keyed"},
                "replayed": false, "losses": []})
        );
    }

    #[test]
    fn a_move_that_waits_ends_when_the_session_stops_being_the_roles_and_moves_nothing() {
        let (hub, told, _history, _dir) = ready_with(ASKING);
        let watching = hub.watch();
        let turn = running(&hub);
        told_of(&watching, "roles/ask").expect("a move waits");
        assert!(hub.unbind("Claude", "s-1"));
        let answer = turn.join().expect("the move ends").expect("a session");
        assert!(!matches!(answer, AtTurn::Moved(_)), "{answer:?}");
        assert!(told.asked.lock().expect("told").is_empty());
        told_within(&watching, "roles/withdrawn", 1).expect("the question is taken back");
        assert!(told_within(&watching, "roles/moved", 1).is_none());
    }

    #[test]
    fn a_move_that_waits_ends_with_the_host_and_its_question_is_withdrawn() {
        let (hub, told, _history, _dir) = ready_with(ASKING);
        let watching = hub.watch();
        let turn = running(&hub);
        told_of(&watching, "roles/ask").expect("a move waits");
        let stopping = std::time::Instant::now();
        assert!(hub.stop(), "a question waited");
        // Said before `stop` returns, so a link that ends right after it has heard.
        let withdrawn = watching.try_recv().expect("the link is told");
        assert_eq!(withdrawn["method"], "roles/withdrawn", "{withdrawn}");
        assert_eq!(
            withdrawn["params"],
            json!({"session": "s-1", "from": {"entry": "Claude", "session": "s-1"}})
        );
        assert_eq!(
            turn.join().expect("the move ends"),
            None,
            "nothing to say of it"
        );
        assert!(stopping.elapsed() < std::time::Duration::from_secs(5));
        assert!(
            told.asked.lock().expect("told").is_empty(),
            "nothing was moved"
        );
        assert!(told_within(&watching, "roles/moved", 1).is_none());
        // A turn that ends from here on asks nothing.
        assert_eq!(running(&hub).join().expect("ends"), None);
        assert!(told_within(&watching, "roles/ask", 1).is_none());
        assert!(!hub.stop(), "no question waits now");
    }

    #[test]
    fn a_move_within_the_harness_never_waits_even_when_the_role_asks() {
        let (hub, told, _history, _dir) = ready_with(ASKING_WITHIN);
        let watching = hub.watch();
        let answer = running(&hub).join().expect("ends").expect("a session");
        assert!(matches!(answer, AtTurn::Moved(_)), "{answer:?}");
        assert_eq!(told.asked.lock().expect("told").len(), 2);
        assert!(told_of(&watching, "roles/moved").is_some());
    }
}

#[test]
fn a_name_left_out_takes_a_member_by_its_entry_its_account_or_an_account_of_its_pool() {
    let config = Config::from_str_in(
        "[host.accounts.one]\nkind = \"anthropic-api-key\"\nid = \"id-one\"\n\
         [host.accounts.two]\nkind = \"anthropic-api-key\"\nid = \"id-two\"\n\
         [host.pools.keys]\nstandard = \"anthropic-api\"\naccounts = [\"two\"]\n\
         [host.agents.Claude]\nharness = \"claude\"\naccounts = [\"one\", \"keys\"]\n\
         [host.agents.plain]\nprogram = \"agent\"\n",
        std::path::Path::new("/canoa"),
    )
    .expect("parses");
    let member = |agent: &str, account: Option<&str>| RoleMember {
        agent: agent.to_owned(),
        account: account.map(str::to_owned),
        ..RoleMember::default()
    };
    let taken = |member: &RoleMember| {
        ["Claude", "plain", "one", "two", "keys", "local"]
            .into_iter()
            .filter(|name| super::runs_on(&config, member, name))
            .collect::<Vec<_>>()
    };
    // A member that names no account runs on its entry's first.
    assert_eq!(taken(&member("Claude", None)), ["Claude", "one"]);
    assert_eq!(taken(&member("Claude", Some("two"))), ["Claude", "two"]);
    assert_eq!(
        taken(&member("Claude", Some("keys"))),
        ["Claude", "two", "keys"]
    );
    assert_eq!(taken(&member("plain", None)), ["plain"]);
    for name in ["Claude", "plain", "one", "keys", "local"] {
        assert!(super::is_named(&config, name), "{name}");
    }
    assert!(!super::is_named(&config, "claude"));
}
