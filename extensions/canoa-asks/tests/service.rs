//! The service through its provider interface, over a real database in a folder of the test's own: the tools an agent calls and the
//! methods the person calls, as the host calls them.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "files and threads are std's"
)]

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Barrier, Mutex, PoisonError};

use canoa::reach::NoReach;
use canoa::session_service::{
    Context, ControlCall, Registration, Seat, ServiceHost, SessionService, SessionStatus, ToolCall,
    Turn, TurnOutcome, Waiting, register,
};
use canoa_asks::config::Config;
use canoa_asks::store::Asks;
use canoa_asks::{AsksService, delivery};
use coqui_acp_api::guatiao::library::Registry;
use serde_json::Value;

static FOLDERS: AtomicUsize = AtomicUsize::new(0);

/// A host that keeps its tables in memory and its files in a folder of its own, and remembers what it was told to push.
struct TestHost {
    dir: PathBuf,
    config: Mutex<String>,
    pushed: Mutex<Vec<(String, String)>>,
    windows: bool,
    /// When set, `state_dir` fails with this message to test storage errors.
    fail_state_dir: Mutex<Option<String>>,
    /// Where each session is, by its id; one not named is unkept.
    sessions: Mutex<BTreeMap<String, SessionStatus>>,
    /// What a turn handed over comes to.
    outcome: Mutex<TurnOutcome>,
    turns: Mutex<Vec<(String, String, Turn)>>,
    opened: Mutex<Vec<(String, String)>>,
    /// What the host was told waits for the person, and what of it was taken back.
    waiting: Mutex<Vec<Waiting>>,
    over: Mutex<Vec<(String, String)>>,
}

impl ServiceHost for TestHost {
    fn config(&self, service: &str) -> Result<String, String> {
        assert_eq!(service, "asks");
        Ok(self
            .config
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone())
    }
    fn set_config(&self, _: &str, _: &[&str], _: Option<&str>) -> Result<(), String> {
        Err("not under test".to_owned())
    }
    fn secret(&self, _: &str, _: &str) -> Result<Option<String>, String> {
        Ok(None)
    }
    fn put_secret(&self, _: &str, _: &str, _: &str) -> Result<(), String> {
        Ok(())
    }
    fn forget_secrets(&self, _: &str) -> Result<(), String> {
        Ok(())
    }
    fn secrets_note(&self) -> Option<String> {
        None
    }
    fn registries(&self) -> Vec<Arc<Registry>> {
        Vec::new()
    }
    fn state_dir(&self, service: &str) -> Result<PathBuf, String> {
        if let Some(why) = locked(&self.fail_state_dir).clone() {
            return Err(why);
        }
        Ok(self.dir.join(service))
    }
    fn publish(&self, method: &str, params: &str) -> Result<(), String> {
        if !self.windows {
            return Err("no window".to_owned());
        }
        self.pushed
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push((method.to_owned(), params.to_owned()));
        Ok(())
    }
    fn new_id(&self) -> Result<String, String> {
        Ok("id".to_owned())
    }
    fn session_status(&self, _: Option<&str>, session: &str) -> SessionStatus {
        locked(&self.sessions)
            .get(session)
            .cloned()
            .unwrap_or_else(|| SessionStatus::at(Seat::Unkept))
    }
    fn start_turn(&self, agent: Option<&str>, session: &str, turn: &Turn) -> TurnOutcome {
        locked(&self.turns).push((
            agent.unwrap_or_default().to_owned(),
            session.to_owned(),
            turn.clone(),
        ));
        locked(&self.outcome).clone()
    }
    fn waiting(&self, waiting: &Waiting) {
        locked(&self.waiting).push(waiting.clone());
    }
    fn waiting_over(&self, event: &str, item: &str) {
        locked(&self.over).push((event.to_owned(), item.to_owned()));
    }
    fn open_session(&self, agent: &str, session: &str, _: Option<&str>) -> Result<(), String> {
        locked(&self.opened).push((agent.to_owned(), session.to_owned()));
        locked(&self.sessions).insert(session.to_owned(), SessionStatus::at(Seat::Open));
        Ok(())
    }
}

fn locked<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The settings of a test's host: the worker looks once and then not again for an hour, so each look is the test's own.
const QUIET: &str = r#"{"tick_ms":3600000}"#;

/// A host, the context that names it and the folders its sessions work in.
struct Rig {
    host: Arc<TestHost>,
    context: Context,
    registration: Option<Registration>,
    base: PathBuf,
    /// Whether this rig made `base`, and removes it: one made over another's home does not.
    made: bool,
}

impl Rig {
    fn new() -> Self {
        Self::with_windows(true)
    }

    fn with_windows(windows: bool) -> Self {
        let base = std::env::temp_dir().join(format!(
            "canoa-asks-{}-{}",
            std::process::id(),
            FOLDERS.fetch_add(1, Ordering::SeqCst)
        ));
        std::fs::create_dir_all(&base).unwrap();
        let mut rig = Self::over(base, windows);
        rig.made = true;
        rig
    }

    fn over(base: PathBuf, windows: bool) -> Self {
        let host = Arc::new(TestHost {
            dir: base.join("home"),
            config: Mutex::new(QUIET.to_owned()),
            pushed: Mutex::new(Vec::new()),
            windows,
            fail_state_dir: Mutex::new(None),
            sessions: Mutex::new(BTreeMap::new()),
            outcome: Mutex::new(TurnOutcome::accepted()),
            turns: Mutex::new(Vec::new()),
            opened: Mutex::new(Vec::new()),
            waiting: Mutex::new(Vec::new()),
            over: Mutex::new(Vec::new()),
        });
        let registration = register(host.clone());
        Self {
            context: registration.context(),
            host,
            registration: Some(registration),
            base,
            made: false,
        }
    }

    fn folder(&self, name: &str) -> String {
        let folder = self.base.join(name);
        std::fs::create_dir_all(&folder).unwrap();
        folder.to_string_lossy().into_owned()
    }

    fn tool(&self, session: &str, folder: Option<&str>, tool: &str, arguments: &str) -> Reply {
        self.tool_as(Some("agent"), session, folder, tool, arguments)
    }

    fn tool_as(
        &self,
        agent: Option<&str>,
        session: &str,
        folder: Option<&str>,
        tool: &str,
        arguments: &str,
    ) -> Reply {
        let (reply, receipt) = self.unwritten_as(agent, session, folder, tool, arguments);
        if let Some(receipt) = receipt {
            self.written(receipt, true);
        }
        reply
    }

    /// A tool's answer the host has not written yet, with what it is to be told once it has.
    fn unwritten(
        &self,
        session: &str,
        folder: Option<&str>,
        tool: &str,
        arguments: &str,
    ) -> (Reply, Option<String>) {
        self.unwritten_as(Some("agent"), session, folder, tool, arguments)
    }

    fn unwritten_as(
        &self,
        agent: Option<&str>,
        session: &str,
        folder: Option<&str>,
        tool: &str,
        arguments: &str,
    ) -> (Reply, Option<String>) {
        let call = ToolCall::new(tool, arguments)
            .in_session(Some(session.to_owned()), Vec::new())
            .in_folder(folder.map(str::to_owned))
            .in_agent(agent.map(str::to_owned));
        let outcome = AsksService
            .call(self.context.clone(), call, &NoReach)
            .unwrap();
        (
            Reply::of(&outcome.result.expect("an answer")),
            outcome.receipt,
        )
    }

    fn written(&self, receipt: String, written: bool) {
        AsksService
            .written(self.context.clone(), receipt, written, &NoReach)
            .unwrap();
    }

    fn seat(&self, session: &str, status: SessionStatus) {
        locked(&self.host.sessions).insert(session.to_owned(), status);
    }

    fn turns(&self) -> Vec<(String, String, Turn)> {
        locked(&self.host.turns).clone()
    }

    fn outcome(&self, outcome: TurnOutcome) {
        *locked(&self.host.outcome) = outcome;
    }

    /// One look at the asks at the time `now_ms`, under `config`.
    fn step(&self, config: &str, now_ms: i64) {
        let asks = Asks::open(&self.host.dir.join("asks")).unwrap();
        let kept = std::mem::replace(&mut *locked(&self.host.config), config.to_owned());
        let config = Config::of(&*self.host).unwrap();
        *locked(&self.host.config) = kept;
        delivery::step(&*self.host, &asks, &config, now_ms);
    }

    fn ask_now(&self, id: &str) -> Value {
        self.person("read", &format!(r#"{{"id":"{id}"}}"#)).unwrap()["ask"].clone()
    }

    /// A session with one ask the person has answered.
    fn answered(&self, session: &str) -> String {
        let work = self.folder("work");
        let id = self.tool(session, Some(&work), "ask_add", ADD).id();
        self.answer(&id);
        id
    }

    fn answer(&self, id: &str) {
        let revision = self.ask_now(id)["revision"].clone();
        self.person(
            "answer",
            &format!(r#"{{"id":"{id}","revision":{revision},"choices":["1"],"text":"go"}}"#),
        )
        .unwrap();
    }

    fn person(&self, method: &str, params: &str) -> Result<Value, String> {
        let reply = AsksService
            .control(
                self.context.clone(),
                ControlCall::new(method, params),
                &NoReach,
            )
            .unwrap();
        match (reply.result, reply.message) {
            (Some(result), _) => Ok(serde_json::from_str(&result).unwrap()),
            (None, message) => Err(message.unwrap_or_default()),
        }
    }

    fn pushed(&self) -> Vec<(String, String)> {
        self.host
            .pushed
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

impl Drop for Rig {
    fn drop(&mut self) {
        // The host is let go first, so that no file of its is open in the folder.
        drop(self.registration.take());
        if self.made {
            let _ = std::fs::remove_dir_all(&self.base);
        }
    }
}

/// What a tool answered.
struct Reply {
    error: bool,
    body: Value,
}

impl Reply {
    fn of(result: &str) -> Self {
        let wire: Value = serde_json::from_str(result).unwrap();
        let text = wire["content"][0]["text"].as_str().expect("text");
        Self {
            error: wire["isError"].as_bool().unwrap_or(false),
            body: serde_json::from_str(text).unwrap_or_else(|why| panic!("{why}: {text}")),
        }
    }

    fn id(&self) -> String {
        self.body["ask"]["id"].as_str().expect("an ask").to_owned()
    }

    fn revision(&self) -> i64 {
        self.body["ask"]["revision"].as_i64().expect("a revision")
    }

    fn told(&self) -> &[Value] {
        self.body["from_the_person"]
            .as_array()
            .map_or(&[], Vec::as_slice)
    }
}

const ADD: &str = r#"{"title":"Which database?","details":"Postgres or SQLite.","choices":[{"label":"Postgres","recommended":true},{"label":"SQLite"}],"meanwhile":"SQLite for now"}"#;

#[test]
fn an_agent_adds_lists_updates_and_withdraws_and_no_client_is_attached() {
    let rig = Rig::with_windows(false);
    let work = rig.folder("work");
    let added = rig.tool("s1", Some(&work), "ask_add", ADD);
    assert!(!added.error, "{:?}", added.body);
    assert_eq!(added.id(), "a1");
    assert_eq!(added.body["ask"]["state"], "open");
    assert_eq!(added.body["ask"]["kind"], "question");
    assert_eq!(added.body["ask"]["choices"][0]["id"], "1");
    assert_eq!(added.body["ask"]["choices"][0]["recommended"], true);
    assert_eq!(added.body["ask"]["meanwhile"], "SQLite for now");
    assert_eq!(added.revision(), 1);

    let listed = rig.tool("s1", Some(&work), "ask_list", "{}");
    assert_eq!(listed.body["total"], 1);
    assert_eq!(listed.body["asks"][0]["title"], "Which database?");

    let read = rig.tool("s1", Some(&work), "ask_read", r#"{"id":"a1"}"#);
    assert_eq!(read.body["ask"]["details"], "Postgres or SQLite.");

    let updated = rig.tool(
        "s1",
        Some(&work),
        "ask_update",
        r#"{"id":"a1","revision":1,"meanwhile":"Postgres, behind a trait","say":"Changed my mind on the default."}"#,
    );
    assert!(!updated.error, "{:?}", updated.body);
    assert_eq!(updated.revision(), 2);
    assert_eq!(updated.body["ask"]["meanwhile"], "Postgres, behind a trait");
    assert_eq!(updated.body["ask"]["thread"][0]["by"], "agent");

    let withdrawn = rig.tool(
        "s1",
        Some(&work),
        "ask_withdraw",
        r#"{"id":"a1","revision":2,"reason":"The plan dropped the database."}"#,
    );
    assert!(!withdrawn.error, "{:?}", withdrawn.body);
    assert_eq!(withdrawn.body["ask"]["state"], "withdrawn");
    assert_eq!(
        withdrawn.body["ask"]["reason"],
        "The plan dropped the database."
    );
    // Settled asks are still readable, and an active list leaves them out.
    assert_eq!(
        rig.tool("s1", Some(&work), "ask_list", "{}").body["total"],
        0
    );
    assert_eq!(
        rig.tool("s1", Some(&work), "ask_list", r#"{"state":"all"}"#)
            .body["total"],
        1
    );
}

#[test]
fn a_stale_revision_is_refused_and_says_where_the_ask_is() {
    let rig = Rig::new();
    let work = rig.folder("work");
    rig.tool("s1", Some(&work), "ask_add", ADD);
    rig.tool(
        "s1",
        Some(&work),
        "ask_update",
        r#"{"id":"a1","revision":1,"title":"Which store?"}"#,
    );
    let stale = rig.tool(
        "s1",
        Some(&work),
        "ask_update",
        r#"{"id":"a1","revision":1,"title":"Again"}"#,
    );
    assert!(stale.error);
    assert_eq!(stale.body["error"], "stale");
    assert_eq!(stale.body["ask"]["revision"], 2);
    assert_eq!(stale.body["ask"]["title"], "Which store?");
    let stale = rig.tool(
        "s1",
        Some(&work),
        "ask_withdraw",
        r#"{"id":"a1","revision":1,"reason":"x"}"#,
    );
    assert_eq!(stale.body["error"], "stale");
}

#[test]
fn an_agents_try_to_answer_is_refused_in_plain_words_and_changes_nothing() {
    let rig = Rig::new();
    let work = rig.folder("work");
    rig.tool("s1", Some(&work), "ask_add", ADD);
    for arguments in [
        r#"{"id":"a1","revision":1,"answer":"1"}"#,
        r#"{"id":"a1","revision":1,"state":"answered"}"#,
        r#"{"id":"a1","revision":1,"delivered":true}"#,
        r#"{"id":"a1","revision":1,"title":"x","choice":"2"}"#,
    ] {
        let refused = rig.tool("s1", Some(&work), "ask_update", arguments);
        assert!(refused.error, "{arguments}");
        assert_eq!(refused.body["error"], "forbidden", "{arguments}");
        let message = refused.body["message"].as_str().unwrap();
        assert!(message.contains("Only the person answers"), "{message}");
    }
    // Neither can an add carry one.
    let refused = rig.tool(
        "s1",
        Some(&work),
        "ask_add",
        r#"{"title":"x","answer":"yes"}"#,
    );
    assert_eq!(refused.body["error"], "forbidden");
    let ask = rig.person("read", r#"{"id":"a1"}"#).unwrap();
    assert_eq!(ask["ask"]["state"], "open");
    assert_eq!(ask["ask"]["revision"], 1);
    assert_eq!(ask["ask"]["answer"], Value::Null);
    // The schemas the agent reads name no member that is the person's.
    let info = AsksService.describe().unwrap();
    assert_eq!(info.problem(), None);
    for tool in info.tools.iter().filter(|tool| tool.name != "ask_list") {
        let schema: Value = serde_json::from_str(&tool.input_schema).unwrap();
        let members = schema["properties"].as_object().unwrap();
        for name in ["answer", "state", "delivered", "picked"] {
            assert!(!members.contains_key(name), "{} offers {name}", tool.name);
        }
        assert_eq!(schema["additionalProperties"], false, "{}", tool.name);
    }
}

#[test]
fn the_persons_answer_comes_once_with_the_next_result_and_marks_the_ask_delivered() {
    let rig = Rig::new();
    let work = rig.folder("work");
    rig.tool("s1", Some(&work), "ask_add", ADD);
    let answered = rig
        .person(
            "answer",
            r#"{"id":"a1","revision":1,"choices":["2"],"text":"and keep it simple"}"#,
        )
        .unwrap();
    assert_eq!(answered["ask"]["state"], "answered");
    assert_eq!(answered["ask"]["waiting"], true);

    let next = rig.tool("s1", Some(&work), "ask_list", "{}");
    assert_eq!(next.told().len(), 1);
    let told = &next.told()[0];
    assert_eq!(told["id"], "a1");
    assert_eq!(told["title"], "Which database?");
    assert_eq!(told["what"], "answered");
    assert_eq!(told["picked"][0]["label"], "SQLite");
    assert_eq!(told["text"], "and keep it simple");
    assert!(
        next.body["note"]
            .as_str()
            .unwrap()
            .contains("no permission")
    );
    // It is delivered: the person's view says so, and no later result carries it again.
    let after = rig.person("read", r#"{"id":"a1"}"#).unwrap();
    assert_eq!(after["ask"]["state"], "delivered");
    assert_eq!(after["ask"]["waiting"], false);
    assert!(after["ask"]["told_ms"].is_i64());
    assert!(
        rig.tool("s1", Some(&work), "ask_list", "{}")
            .told()
            .is_empty()
    );
    // A refusal carries nothing the next call would lose: ask again after another answer.
    rig.tool("s1", Some(&work), "ask_add", r#"{"title":"Second"}"#);
    rig.person("answer", r#"{"id":"a2","revision":1,"text":"yes"}"#)
        .unwrap();
    let refused = rig.tool("s1", Some(&work), "ask_read", r#"{"id":"nope"}"#);
    assert!(refused.error);
    assert_eq!(refused.told().len(), 1);
    assert_eq!(refused.told()[0]["id"], "a2");
}

#[test]
fn an_answer_given_while_the_agents_calls_are_under_way_is_delivered_once() {
    for _ in 0..8 {
        let rig = Arc::new(Rig::new());
        let work = rig.folder("work");
        rig.tool("s1", Some(&work), "ask_add", ADD);
        let gate = Arc::new(Barrier::new(4));
        let seen = Arc::new(AtomicUsize::new(0));
        let mut threads = Vec::new();
        for _ in 0..3 {
            let (rig, work, gate, seen) = (rig.clone(), work.clone(), gate.clone(), seen.clone());
            threads.push(std::thread::spawn(move || {
                gate.wait();
                for _ in 0..12 {
                    let reply = rig.tool("s1", Some(&work), "ask_list", "{}");
                    seen.fetch_add(reply.told().len(), Ordering::SeqCst);
                }
            }));
        }
        gate.wait();
        rig.person("answer", r#"{"id":"a1","revision":1,"choices":["1"]}"#)
            .unwrap();
        for thread in threads {
            thread.join().unwrap();
        }
        // Whatever the agent's calls had not yet carried it, one more does, and never twice.
        seen.fetch_add(
            rig.tool("s1", Some(&work), "ask_list", "{}").told().len(),
            Ordering::SeqCst,
        );
        assert_eq!(seen.load(Ordering::SeqCst), 1);
    }
}

#[test]
fn two_sessions_changing_one_ask_at_once_make_one_change_and_one_stale() {
    for _ in 0..8 {
        let rig = Arc::new(Rig::new());
        let work = rig.folder("work");
        rig.tool("s1", Some(&work), "ask_add", ADD);
        let gate = Arc::new(Barrier::new(2));
        let mut threads = Vec::new();
        for (session, title) in [("s1", "From one"), ("s2", "From two")] {
            let (rig, work, gate) = (rig.clone(), work.clone(), gate.clone());
            threads.push(std::thread::spawn(move || {
                gate.wait();
                rig.tool(
                    session,
                    Some(&work),
                    "ask_update",
                    &format!(r#"{{"id":"a1","revision":1,"title":"{title}"}}"#),
                )
            }));
        }
        let replies: Vec<Reply> = threads
            .into_iter()
            .map(|thread| thread.join().unwrap())
            .collect();
        assert_eq!(replies.iter().filter(|reply| !reply.error).count(), 1);
        let stale: Vec<_> = replies.iter().filter(|reply| reply.error).collect();
        assert_eq!(stale.len(), 1);
        assert_eq!(stale[0].body["error"], "stale");
        let kept = rig.person("read", r#"{"id":"a1"}"#).unwrap();
        assert_eq!(kept["ask"]["revision"], 2);
    }
}

#[test]
fn the_person_and_the_agent_changing_one_ask_at_once_do_not_overwrite_each_other() {
    for _ in 0..8 {
        let rig = Arc::new(Rig::new());
        let work = rig.folder("work");
        rig.tool("s1", Some(&work), "ask_add", ADD);
        let gate = Arc::new(Barrier::new(2));
        let agent = {
            let (rig, work, gate) = (rig.clone(), work.clone(), gate.clone());
            std::thread::spawn(move || {
                gate.wait();
                rig.tool(
                    "s1",
                    Some(&work),
                    "ask_update",
                    r#"{"id":"a1","revision":1,"details":"New"}"#,
                )
            })
        };
        gate.wait();
        let person = rig.person("answer", r#"{"id":"a1","revision":1,"text":"yes"}"#);
        let agent = agent.join().unwrap();
        // Exactly one of them read revision 1 and wrote; the other was told it moved.
        assert_eq!(
            person.is_ok() as u8 + (!agent.error) as u8,
            1,
            "{person:?} {:?}",
            agent.body
        );
    }
}

#[test]
fn asks_survive_a_restart_and_an_answer_given_before_it_is_delivered_after() {
    let first = Rig::new();
    let work = first.folder("work");
    first.tool("s1", Some(&work), "ask_add", ADD);
    first
        .person("answer", r#"{"id":"a1","revision":1,"choices":["1"]}"#)
        .unwrap();
    // Another host over the same home: no call of the first is in flight, so nothing of it is held but the file.
    let second = Rig::over(first.base.clone(), true);
    assert!(
        second
            .base
            .join("home")
            .join("asks")
            .join("asks.sqlite3")
            .is_file()
    );
    let work = second.folder("work");
    let listed = second.person("list", "{}").unwrap();
    assert_eq!(listed["total"], 1);
    assert_eq!(listed["asks"][0]["state"], "answered");
    let next = second.tool("s1", Some(&work), "ask_list", r#"{"state":"all"}"#);
    assert_eq!(next.told().len(), 1);
    assert_eq!(next.told()[0]["picked"][0]["label"], "Postgres");
    // Ids are never used twice, a restart in between included.
    let added = second.tool("s1", Some(&work), "ask_add", r#"{"title":"Next"}"#);
    assert_eq!(added.id(), "a2");
}

#[test]
fn an_id_is_never_given_twice() {
    let rig = Rig::new();
    let work = rig.folder("work");
    let mut seen = Vec::new();
    for round in 0..4 {
        let added = rig.tool("s1", Some(&work), "ask_add", r#"{"title":"Again"}"#);
        let id = added.id();
        assert!(!seen.contains(&id), "{id} again");
        seen.push(id.clone());
        let revision = added.revision();
        rig.tool(
            "s1",
            Some(&work),
            "ask_withdraw",
            &format!(r#"{{"id":"{id}","revision":{revision},"reason":"round {round}"}}"#),
        );
    }
    assert_eq!(seen, ["a1", "a2", "a3", "a4"]);
}

#[test]
fn a_session_of_another_workspace_sees_nothing_of_it() {
    let rig = Rig::new();
    let (here, there) = (rig.folder("repo"), rig.folder("repo-worktree"));
    rig.tool("s1", Some(&here), "ask_add", ADD);
    // Another conversation of the same folder takes over what the first left.
    let same = rig.tool("s2", Some(&here), "ask_list", r#"{"scope":"workspace"}"#);
    assert_eq!(same.body["total"], 1);
    assert_eq!(same.body["scope"], "workspace");
    // Its own session has none of its own.
    assert_eq!(
        rig.tool("s2", Some(&here), "ask_list", "{}").body["total"],
        0
    );
    // A worktree of the same repository is another place: it lists none, reads none, changes none.
    let other = rig.tool(
        "s3",
        Some(&there),
        "ask_list",
        r#"{"scope":"workspace","state":"all"}"#,
    );
    assert_eq!(other.body["total"], 0);
    let read = rig.tool("s3", Some(&there), "ask_read", r#"{"id":"a1"}"#);
    assert_eq!(read.body["error"], "not_found");
    let update = rig.tool(
        "s3",
        Some(&there),
        "ask_update",
        r#"{"id":"a1","revision":1,"title":"x"}"#,
    );
    assert_eq!(update.body["error"], "not_found");
    let withdraw = rig.tool(
        "s3",
        Some(&there),
        "ask_withdraw",
        r#"{"id":"a1","revision":1,"reason":"x"}"#,
    );
    assert_eq!(withdraw.body["error"], "not_found");
    // Nor is an answer to it given to that session.
    rig.person("answer", r#"{"id":"a1","revision":1,"text":"yes"}"#)
        .unwrap();
    assert!(
        rig.tool("s3", Some(&there), "ask_list", "{}")
            .told()
            .is_empty()
    );
    // A session with no folder has only its own.
    let none = rig.tool("s4", None, "ask_list", r#"{"scope":"workspace"}"#);
    assert_eq!(none.body["total"], 0);
    assert_eq!(none.body["scope"], "session");
}

#[test]
fn changing_an_ask_of_the_workspace_takes_it_over_and_its_answer_goes_to_the_new_session() {
    let rig = Rig::new();
    let work = rig.folder("work");
    rig.tool("s1", Some(&work), "ask_add", ADD);
    let updated = rig.tool(
        "s2",
        Some(&work),
        "ask_update",
        r#"{"id":"a1","revision":1,"say":"Still needed."}"#,
    );
    assert!(!updated.error, "{:?}", updated.body);
    assert_eq!(updated.body["ask"]["session"], "s2");
    rig.person("answer", r#"{"id":"a1","revision":2,"choices":["1"]}"#)
        .unwrap();
    assert!(
        rig.tool("s1", Some(&work), "ask_list", "{}")
            .told()
            .is_empty()
    );
    assert_eq!(
        rig.tool("s2", Some(&work), "ask_list", "{}").told().len(),
        1
    );
}

#[test]
fn text_that_hides_or_runs_long_is_refused_naming_the_field() {
    let rig = Rig::new();
    let work = rig.folder("work");
    let hidden = rig.tool(
        "s1",
        Some(&work),
        "ask_add",
        "{\"title\":\"ok\\u202Eevil\"}",
    );
    assert_eq!(hidden.body["error"], "hidden_character");
    assert!(hidden.body["message"].as_str().unwrap().contains("title"));
    let hidden = rig.tool(
        "s1",
        Some(&work),
        "ask_add",
        "{\"title\":\"ok\",\"details\":\"a\\u200Bb\"}",
    );
    assert_eq!(hidden.body["error"], "hidden_character");
    let hidden = rig.tool(
        "s1",
        Some(&work),
        "ask_add",
        "{\"title\":\"ok\",\"references\":[\"a\\nb\"]}",
    );
    assert_eq!(hidden.body["error"], "hidden_character");
    let long = rig.tool(
        "s1",
        Some(&work),
        "ask_add",
        &format!(r#"{{"title":"{}"}}"#, "x".repeat(300)),
    );
    assert_eq!(long.body["error"], "invalid");
    let blank = rig.tool("s1", Some(&work), "ask_add", r#"{"title":"   "}"#);
    assert_eq!(blank.body["error"], "invalid");
    // Lines of details are text.
    let fine = rig.tool(
        "s1",
        Some(&work),
        "ask_add",
        "{\"title\":\"ok\",\"details\":\"a\\n\\nb\"}",
    );
    assert!(!fine.error, "{:?}", fine.body);
    assert_eq!(rig.person("list", "{}").unwrap()["total"], 1);
}

#[test]
fn wrong_arguments_are_refused_naming_the_member() {
    let rig = Rig::new();
    let work = rig.folder("work");
    let refused = rig.tool(
        "s1",
        Some(&work),
        "ask_add",
        r#"{"title":"x","kind":"riddle"}"#,
    );
    assert_eq!(refused.body["error"], "invalid");
    let refused = rig.tool(
        "s1",
        Some(&work),
        "ask_add",
        r#"{"title":"x","colour":"red"}"#,
    );
    assert_eq!(refused.body["error"], "invalid");
    assert!(refused.body["message"].as_str().unwrap().contains("colour"));
    let refused = rig.tool(
        "s1",
        Some(&work),
        "ask_update",
        r#"{"id":"a1","revision":1}"#,
    );
    assert_eq!(refused.body["error"], "not_found");
    rig.tool("s1", Some(&work), "ask_add", r#"{"title":"x"}"#);
    let refused = rig.tool(
        "s1",
        Some(&work),
        "ask_update",
        r#"{"id":"a1","revision":1}"#,
    );
    assert_eq!(refused.body["error"], "invalid");
    let refused = rig.tool("nobody-knows", None, "ask_nothing", "{}");
    assert_eq!(refused.body["error"], "invalid");
}

#[test]
fn a_call_from_no_known_session_is_refused() {
    let rig = Rig::new();
    let outcome = AsksService
        .call(
            rig.context.clone(),
            ToolCall::new("ask_list", "{}"),
            &NoReach,
        )
        .unwrap();
    let wire: Value = serde_json::from_str(&outcome.result.unwrap()).unwrap();
    assert_eq!(wire["isError"], true);
}

#[test]
fn an_answer_changes_until_it_is_delivered_and_after_that_a_follow_up_opens_the_ask_again() {
    let rig = Rig::new();
    let work = rig.folder("work");
    rig.tool("s1", Some(&work), "ask_add", ADD);
    let first = rig
        .person("answer", r#"{"id":"a1","revision":1,"choices":["1"]}"#)
        .unwrap();
    assert_eq!(first["ask"]["revision"], 2);
    let changed = rig
        .person("answer", r#"{"id":"a1","revision":2,"choices":["2"]}"#)
        .unwrap();
    assert_eq!(changed["ask"]["answer"]["choices"][0], "2");
    // What the agent is given is the answer as it stands.
    let told = rig.tool("s1", Some(&work), "ask_list", "{}");
    assert_eq!(told.told().len(), 1);
    assert_eq!(told.told()[0]["picked"][0]["label"], "SQLite");
    // Delivered: a change of the answer is refused; a follow-up is the way.
    let refused = rig
        .person("answer", r#"{"id":"a1","revision":5,"choices":["1"]}"#)
        .unwrap_err();
    assert!(refused.contains("cannot be answered"), "{refused}");
    let followed = rig
        .person(
            "reply",
            r#"{"id":"a1","revision":5,"text":"Why not Postgres?"}"#,
        )
        .unwrap();
    assert_eq!(followed["ask"]["state"], "open");
    assert_eq!(followed["ask"]["waiting"], true);
    let asked = rig.tool("s1", Some(&work), "ask_list", "{}");
    assert_eq!(asked.told()[0]["what"], "asked");
    assert_eq!(asked.told()[0]["follow_ups"][0], "Why not Postgres?");
    // The agent answers in the thread, and a lines it was given are not given again.
    let said = rig.tool(
        "s1",
        Some(&work),
        "ask_update",
        r#"{"id":"a1","revision":8,"say":"It needs a server."}"#,
    );
    assert!(!said.error, "{:?}", said.body);
    assert!(said.told().is_empty());
    assert_eq!(said.body["ask"]["thread"][1]["by"], "agent");
}

#[test]
fn the_person_puts_an_ask_off_sets_it_aside_and_reopens_it() {
    let rig = Rig::new();
    let work = rig.folder("work");
    rig.tool("s1", Some(&work), "ask_add", ADD);
    let later = rig
        .person(
            "later",
            r#"{"id":"a1","revision":1,"until_ms":4102444800000}"#,
        )
        .unwrap();
    assert_eq!(later["ask"]["state"], "open");
    assert_eq!(later["ask"]["later_until_ms"], 4_102_444_800_000_i64);
    // Not due until then, and the agent is told nothing of it.
    assert_eq!(rig.person("list", r#"{"due":true}"#).unwrap()["total"], 0);
    assert_eq!(
        rig.person("list", r#"{"state":"open"}"#).unwrap()["total"],
        1
    );
    assert!(
        rig.tool("s1", Some(&work), "ask_list", "{}")
            .told()
            .is_empty()
    );

    let dismissed = rig
        .person("dismiss", r#"{"id":"a1","revision":2,"text":"your call"}"#)
        .unwrap();
    assert_eq!(dismissed["ask"]["state"], "dismissed");
    let told = rig.tool("s1", Some(&work), "ask_list", r#"{"state":"all"}"#);
    assert_eq!(told.told()[0]["what"], "dismissed");
    assert_eq!(told.told()[0]["follow_ups"][0], "your call");
    // An agent cannot change what the person set aside.
    let refused = rig.tool(
        "s1",
        Some(&work),
        "ask_update",
        r#"{"id":"a1","revision":5,"title":"x"}"#,
    );
    assert_eq!(refused.body["error"], "settled");
    let reopened = rig.person("reopen", r#"{"id":"a1","revision":5}"#).unwrap();
    assert_eq!(reopened["ask"]["state"], "open");
    assert_eq!(reopened["ask"]["waiting"], false);
}

#[test]
fn reopening_an_answer_that_was_not_delivered_takes_it_back() {
    let rig = Rig::new();
    let work = rig.folder("work");
    rig.tool("s1", Some(&work), "ask_add", ADD);
    rig.person("answer", r#"{"id":"a1","revision":1,"choices":["1"]}"#)
        .unwrap();
    let reopened = rig.person("reopen", r#"{"id":"a1","revision":2}"#).unwrap();
    assert_eq!(reopened["ask"]["answer"], Value::Null);
    assert!(
        rig.tool("s1", Some(&work), "ask_list", "{}")
            .told()
            .is_empty()
    );
}

#[test]
fn the_persons_changes_name_the_revision_and_check_what_they_pick() {
    let rig = Rig::new();
    let work = rig.folder("work");
    rig.tool("s1", Some(&work), "ask_add", ADD);
    let stale = rig
        .person("answer", r#"{"id":"a1","revision":9,"text":"x"}"#)
        .unwrap_err();
    assert!(stale.contains("revision 1"), "{stale}");
    let none = rig
        .person("answer", r#"{"id":"a1","revision":1}"#)
        .unwrap_err();
    assert!(none.contains("pick a choice"), "{none}");
    let unknown = rig
        .person("answer", r#"{"id":"a1","revision":1,"choices":["7"]}"#)
        .unwrap_err();
    assert!(unknown.contains("no choice 7"), "{unknown}");
    let several = rig
        .person("answer", r#"{"id":"a1","revision":1,"choices":["1","2"]}"#)
        .unwrap_err();
    assert!(several.contains("one choice"), "{several}");
    assert!(rig.person("read", r#"{"id":"a99"}"#).is_err());
    assert!(
        rig.person("answer", r#"{"id":"a1","revision":"one"}"#)
            .unwrap_err()
            .contains("revision")
    );
    assert!(
        rig.person("answer", r#"{"id":"a1","revision":1,"answer":"x"}"#)
            .is_err()
    );
    assert!(rig.person("nothing", "{}").is_err());
    // An ask that allows several takes several.
    rig.tool(
        "s1",
        Some(&work),
        "ask_add",
        r#"{"title":"Both?","multiple":true,"choices":[{"label":"a"},{"label":"b"}]}"#,
    );
    let both = rig
        .person(
            "answer",
            r#"{"id":"a2","revision":1,"choices":["1","2","2"]}"#,
        )
        .unwrap();
    assert_eq!(
        both["ask"]["answer"]["choices"].as_array().unwrap().len(),
        2
    );
}

#[test]
fn an_answer_to_what_the_agent_has_since_changed_is_refused_so_the_person_answers_what_they_read() {
    let rig = Rig::new();
    let work = rig.folder("work");
    rig.tool("s1", Some(&work), "ask_add", ADD);
    let read = rig.person("read", r#"{"id":"a1"}"#).unwrap();
    assert_eq!(read["ask"]["revision"], 1);
    rig.tool(
        "s1",
        Some(&work),
        "ask_update",
        r#"{"id":"a1","revision":1,"details":"Now with a third option."}"#,
    );
    let refused = rig
        .person("answer", r#"{"id":"a1","revision":1,"choices":["1"]}"#)
        .unwrap_err();
    assert!(refused.contains("revision 2"), "{refused}");
    assert_eq!(
        rig.person("read", r#"{"id":"a1"}"#).unwrap()["ask"]["state"],
        "open"
    );
    assert!(
        rig.person("dismiss", r#"{"id":"a1","revision":1}"#)
            .is_err()
    );
}

#[test]
fn a_change_is_pushed_to_the_windows_with_what_moved_and_none_of_the_data() {
    let rig = Rig::new();
    let work = rig.folder("work");
    rig.tool("s1", Some(&work), "ask_add", ADD);
    rig.person("answer", r#"{"id":"a1","revision":1,"text":"secret plan"}"#)
        .unwrap();
    rig.tool("s1", Some(&work), "ask_list", "{}");
    let pushed = rig.pushed();
    assert!(pushed.iter().all(|(method, _)| method == "asks/changed"));
    let moves: Vec<Value> = pushed
        .iter()
        .map(|(_, params)| serde_json::from_str(params).unwrap())
        .collect();
    assert_eq!(moves.len(), 4, "{moves:?}");
    assert_eq!(
        (moves[0]["by"].as_str(), moves[0]["state"].as_str()),
        (Some("agent"), Some("open"))
    );
    assert_eq!(
        (moves[1]["by"].as_str(), moves[1]["state"].as_str()),
        (Some("person"), Some("answered"))
    );
    assert_eq!(
        (moves[3]["by"].as_str(), moves[3]["state"].as_str()),
        (Some("agent"), Some("delivered"))
    );
    assert!(
        pushed.iter().all(
            |(_, params)| !params.contains("Which database") && !params.contains("secret plan")
        )
    );
}

#[test]
fn the_tools_are_on_unless_the_table_turns_them_off_and_a_stray_key_is_refused() {
    let rig = Rig::new();
    assert!(
        AsksService
            .offered(rig.context.clone(), &NoReach, false)
            .unwrap()
    );
    assert!(
        AsksService
            .offered(rig.context.clone(), &NoReach, true)
            .unwrap()
    );
    *rig.host.config.lock().unwrap() = r#"{"tools":false}"#.to_owned();
    assert!(
        !AsksService
            .offered(rig.context.clone(), &NoReach, false)
            .unwrap()
    );
    // The asks stay readable.
    assert!(rig.person("list", "{}").is_ok());
    *rig.host.config.lock().unwrap() = r#"{"toolz":true}"#.to_owned();
    assert!(
        !AsksService
            .offered(rig.context.clone(), &NoReach, false)
            .unwrap()
    );
    *rig.host.config.lock().unwrap() = r#"{"limits":{"choices":1,"title_bytes":9}}"#.to_owned();
    assert!(
        !AsksService
            .offered(rig.context.clone(), &NoReach, false)
            .unwrap()
    );
}

#[test]
fn a_limit_is_a_setting_and_the_open_asks_of_a_folder_are_counted() {
    let rig = Rig::new();
    let work = rig.folder("work");
    *rig.host.config.lock().unwrap() =
        r#"{"limits":{"choices":1,"open_entries":2,"name_bytes":8}}"#.to_owned();
    let many = rig.tool(
        "s1",
        Some(&work),
        "ask_add",
        r#"{"title":"x","choices":[{"label":"a"},{"label":"b"}]}"#,
    );
    assert_eq!(many.body["error"], "invalid");
    let long = rig.tool(
        "s1",
        Some(&work),
        "ask_add",
        r#"{"title":"much too long a title"}"#,
    );
    assert_eq!(long.body["error"], "invalid");
    rig.tool("s1", Some(&work), "ask_add", r#"{"title":"one"}"#);
    rig.tool("s1", Some(&work), "ask_add", r#"{"title":"two"}"#);
    let full = rig.tool("s1", Some(&work), "ask_add", r#"{"title":"three"}"#);
    assert_eq!(full.body["error"], "full");
    // Withdrawing one makes room, and another folder has its own count.
    rig.tool(
        "s1",
        Some(&work),
        "ask_withdraw",
        r#"{"id":"a1","revision":1,"reason":"done"}"#,
    );
    assert!(
        !rig.tool("s1", Some(&work), "ask_add", r#"{"title":"three"}"#)
            .error
    );
    assert!(
        !rig.tool(
            "s2",
            Some(&rig.folder("other")),
            "ask_add",
            r#"{"title":"one"}"#
        )
        .error
    );
}

#[test]
fn the_list_finds_by_words_and_says_how_many_there_are() {
    let rig = Rig::new();
    let work = rig.folder("work");
    rig.tool(
        "s1",
        Some(&work),
        "ask_add",
        r#"{"title":"Database choice","details":"postgres"}"#,
    );
    rig.tool("s1", Some(&work), "ask_add", r#"{"title":"Release date"}"#);
    let found = rig.tool(
        "s1",
        Some(&work),
        "ask_list",
        r#"{"words":"POSTGRES nothing"}"#,
    );
    assert_eq!(found.body["total"], 1);
    assert_eq!(found.body["asks"][0]["title"], "Database choice");
    let all = rig.person("list", "{}").unwrap();
    assert_eq!(all["total"], 2);
    assert_eq!(all["counts"]["open"], 2);
    assert_eq!(
        rig.person("list", r#"{"limit":1}"#).unwrap()["asks"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
}

/// A time the answers given so far are older than any wait for each other.
fn later() -> i64 {
    now() + 60_000
}

fn now() -> i64 {
    i64::try_from(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_millis(),
    )
    .unwrap()
}

#[test]
fn an_idle_session_is_handed_one_turn_with_the_answer_once_the_wait_is_over() {
    let rig = Rig::new();
    rig.seat("s1", SessionStatus::at(Seat::Open));
    let id = rig.answered("s1");

    rig.step("{}", now());
    assert!(
        rig.turns().is_empty(),
        "the answers still wait for each other"
    );

    rig.step("{}", later());
    let turns = rig.turns();
    assert_eq!(turns.len(), 1);
    let (agent, session, turn) = &turns[0];
    assert_eq!((agent.as_str(), session.as_str()), ("agent", "s1"));
    assert_eq!(turn.refs, std::slice::from_ref(&id));
    for part in [&id, "Which database?", "\"Postgres\"", "go", "permission"] {
        assert!(turn.text.contains(part), "{part}: {}", turn.text);
    }
    let ask = rig.ask_now(&id);
    assert_eq!(
        (ask["delivery"].as_str(), ask["state"].as_str()),
        (Some("given"), Some("delivered"))
    );
    assert_eq!(ask["agent"], "agent");

    rig.step("{}", later());
    assert_eq!(rig.turns().len(), 1, "never twice");
}

#[test]
fn two_answers_close_together_go_in_one_turn_and_two_sessions_get_their_own() {
    let rig = Rig::new();
    rig.seat("s1", SessionStatus::at(Seat::Open));
    rig.seat("s2", SessionStatus::at(Seat::Open));
    // Added first: a tool's result would carry an answer that already waited.
    let work = rig.folder("work");
    let [first, second, other] =
        ["s1", "s1", "s2"].map(|session| rig.tool(session, Some(&work), "ask_add", ADD).id());
    for id in [&first, &second, &other] {
        rig.answer(id);
    }

    rig.step(r#"{"together_seconds":30}"#, now() + 20_000);
    assert!(rig.turns().is_empty());
    rig.step("{}", later());
    let mut turns: Vec<(String, Vec<String>)> = rig
        .turns()
        .into_iter()
        .map(|(_, session, turn)| (session, turn.refs))
        .collect();
    turns.sort();
    assert_eq!(
        turns,
        [
            ("s1".to_owned(), vec![first, second]),
            ("s2".to_owned(), vec![other])
        ]
    );
}

#[test]
fn a_running_turn_takes_the_answer_with_its_next_tool_and_it_is_given_once_that_is_written() {
    let rig = Rig::new();
    let mut running = SessionStatus::at(Seat::Open);
    running.turn_running = true;
    rig.seat("s1", running);
    let id = rig.answered("s1");
    rig.step("{}", later());
    assert!(rig.turns().is_empty());

    let (told, receipt) = rig.unwritten("s1", None, "ask_list", "{}");
    assert_eq!(told.told().len(), 1);
    assert_eq!(rig.ask_now(&id)["delivery"], "sending");
    assert_eq!(rig.ask_now(&id)["state"], "answered");
    rig.seat("s1", SessionStatus::at(Seat::Open));
    rig.step("{}", later());
    assert!(
        rig.turns().is_empty(),
        "what is being sent is not sent again"
    );

    rig.written(receipt.unwrap(), true);
    let ask = rig.ask_now(&id);
    assert_eq!(
        (ask["delivery"].as_str(), ask["state"].as_str()),
        (Some("given"), Some("delivered"))
    );
}

#[test]
fn a_result_that_was_not_written_leaves_the_answer_not_confirmed_until_the_person_sends_it_again() {
    let rig = Rig::new();
    let id = rig.answered("s1");
    let (_, receipt) = rig.unwritten("s1", None, "ask_list", "{}");
    rig.written(receipt.unwrap(), false);
    assert_eq!(rig.ask_now(&id)["delivery"], "not_confirmed");
    assert!(rig.tool("s1", None, "ask_list", "{}").told().is_empty());

    let revision = rig.ask_now(&id)["revision"].clone();
    rig.person(
        "send_again",
        &format!(r#"{{"id":"{id}","revision":{revision}}}"#),
    )
    .unwrap();
    assert_eq!(rig.tool("s1", None, "ask_list", "{}").told().len(), 1);
    assert_eq!(rig.ask_now(&id)["delivery"], "given");
}

#[test]
fn a_link_cut_before_the_agent_answered_is_not_confirmed_and_a_restart_sends_nothing() {
    let rig = Rig::new();
    rig.seat("s1", SessionStatus::at(Seat::Open));
    let id = rig.answered("s1");
    rig.outcome(TurnOutcome::unknown("the link broke"));
    rig.step("{}", later());
    assert_eq!(rig.ask_now(&id)["delivery"], "not_confirmed");
    rig.step("{}", later() + 3_600_000);
    assert_eq!(rig.turns().len(), 1);

    let again = Rig::over(rig.base.clone(), true);
    again.seat("s1", SessionStatus::at(Seat::Open));
    assert_eq!(again.ask_now(&id)["delivery"], "not_confirmed");
    again.step("{}", later() + 3_600_000);
    assert!(again.turns().is_empty());
}

#[test]
fn a_restart_between_the_sending_and_the_answer_leaves_it_not_confirmed() {
    let rig = Rig::new();
    let id = rig.answered("s1");
    let (_, receipt) = rig.unwritten("s1", None, "ask_list", "{}");
    assert!(receipt.is_some());

    let again = Rig::over(rig.base.clone(), true);
    again.seat("s1", SessionStatus::at(Seat::Open));
    // A command or a run that reads the same asks leaves a sending under way as it is; the host that serves again does not.
    assert_eq!(again.ask_now(&id)["delivery"], "sending");
    AsksService
        .serving(again.context.clone(), &NoReach)
        .unwrap();
    assert_eq!(again.ask_now(&id)["delivery"], "not_confirmed");
    again.step("{}", later());
    assert!(again.turns().is_empty());
}

#[test]
fn a_reply_given_while_an_answer_is_on_its_way_is_not_lost() {
    let rig = Rig::new();
    let id = rig.answered("s1");
    let (_, receipt) = rig.unwritten("s1", None, "ask_list", "{}");
    let revision = rig.ask_now(&id)["revision"].clone();
    rig.person(
        "reply",
        &format!(r#"{{"id":"{id}","revision":{revision},"text":"and the cache?"}}"#),
    )
    .unwrap();
    rig.written(receipt.unwrap(), true);
    assert_eq!(rig.ask_now(&id)["delivery"], "waiting");
    let next = rig.tool("s1", None, "ask_list", "{}");
    assert_eq!(next.told()[0]["follow_ups"][0], "and the cache?");
}

#[test]
fn a_session_that_cannot_take_a_turn_says_why_and_is_given_it_when_it_can() {
    for (status, why, code) in [
        (SessionStatus::at(Seat::Closed), "closed", "closed"),
        (
            SessionStatus::at(Seat::Unkept),
            "ends with its connection",
            "unkept",
        ),
        (
            {
                let mut status = SessionStatus::at(Seat::Open);
                status.permissions = 1;
                status
            },
            "permission",
            "permission",
        ),
        (
            {
                let mut status = SessionStatus::at(Seat::Open);
                status.queued = 1;
                status
            },
            "queued",
            "queued",
        ),
    ] {
        let rig = Rig::new();
        rig.seat("s1", status);
        let id = rig.answered("s1");
        rig.step("{}", later());
        assert!(rig.turns().is_empty(), "{why}");
        let held = rig.ask_now(&id);
        assert!(held["held"].as_str().expect(why).contains(why), "{held}");
        assert_eq!(held["held_code"], code, "{held}");
        assert_eq!(held["delivery"], "waiting");

        rig.seat("s1", SessionStatus::at(Seat::Open));
        rig.step("{}", later());
        assert_eq!(rig.turns().len(), 1, "{why}");
        assert_eq!(rig.ask_now(&id)["delivery"], "given");
    }
}

#[test]
fn with_continue_off_no_turn_is_made_and_the_tools_still_carry_the_answer() {
    let rig = Rig::new();
    rig.seat("s1", SessionStatus::at(Seat::Open));
    let id = rig.answered("s1");
    rig.step(r#"{"continue":false}"#, later());
    assert!(rig.turns().is_empty());
    assert!(
        rig.ask_now(&id)["held"]
            .as_str()
            .unwrap()
            .contains("continue = false")
    );
    assert_eq!(rig.ask_now(&id)["held_code"], "off");
    rig.step(r#"{"continue":false,"language":"es"}"#, later());
    assert_eq!(rig.ask_now(&id)["held_code"], "off");
    assert_eq!(rig.tool("s1", None, "ask_list", "{}").told().len(), 1);
}

#[test]
fn a_turn_a_limit_refused_waits_for_the_limit_and_continue_now_tries_at_once() {
    let rig = Rig::new();
    rig.seat("s1", SessionStatus::at(Seat::Open));
    let id = rig.answered("s1");
    let resets = later() + 7_200_000;
    rig.outcome(TurnOutcome::refused("the limit daily stops new turns").not_before(Some(resets)));
    rig.step("{}", later());
    let held = rig.ask_now(&id);
    assert_eq!(held["delivery"], "waiting");
    assert!(
        held["held"].as_str().unwrap().contains("limit daily"),
        "{held}"
    );
    // A limit's words are its own, so a client shows them as they are.
    assert!(held["held_code"].is_null(), "{held}");

    // Past the retry time of the settings, before the limit's end.
    rig.step("{}", later() + 3_600_000);
    assert_eq!(rig.turns().len(), 1);

    rig.outcome(TurnOutcome::accepted());
    let now = rig
        .person("continue", &format!(r#"{{"id":"{id}"}}"#))
        .unwrap();
    assert_eq!(now["ask"]["delivery"], "given");
    assert_eq!(locked(&rig.host.opened).len(), 1);
}

#[test]
fn a_busy_session_is_tried_again_and_a_refusal_with_no_time_after_the_settings_one() {
    let rig = Rig::new();
    rig.seat("s1", SessionStatus::at(Seat::Open));
    let id = rig.answered("s1");
    rig.outcome(TurnOutcome::busy("a turn is running"));
    rig.step("{}", later());
    assert!(rig.ask_now(&id)["held"].is_null());
    rig.outcome(TurnOutcome::refused("no"));
    let at = later();
    rig.step("{}", at);
    rig.step("{}", at + 1000);
    assert_eq!(rig.turns().len(), 2);
    rig.outcome(TurnOutcome::accepted());
    rig.step("{}", at + 301_000);
    assert_eq!(rig.turns().len(), 3);
    assert_eq!(rig.ask_now(&id)["delivery"], "given");
}

#[test]
fn the_words_of_a_turn_are_spanish_when_the_setting_says_so() {
    let rig = Rig::new();
    rig.seat("s1", SessionStatus::at(Seat::Open));
    rig.answered("s1");
    rig.step(r#"{"language":"es-PR"}"#, later());
    let text = &rig.turns()[0].2.text;
    assert!(
        text.contains("permiso") && text.contains("eligió:"),
        "{text}"
    );
}

#[test]
fn the_worker_of_a_host_hands_the_turn_by_itself() {
    let rig = Rig::new();
    *locked(&rig.host.config) = r#"{"tick_ms":20,"together_seconds":0}"#.to_owned();
    rig.seat("s1", SessionStatus::at(Seat::Open));
    let id = rig.answered("s1");
    // A host that only runs one command or one run never says it serves, so nothing is handed by itself.
    std::thread::sleep(std::time::Duration::from_millis(200));
    assert_eq!(rig.turns().len(), 0);
    AsksService.serving(rig.context.clone(), &NoReach).unwrap();
    let end = std::time::Instant::now() + std::time::Duration::from_secs(30);
    while rig.ask_now(&id)["delivery"] != "given" {
        assert!(std::time::Instant::now() < end);
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    assert_eq!(rig.turns().len(), 1);
}

#[test]
fn an_ask_another_program_writes_is_told_by_the_serving_host() {
    let rig = Rig::new();
    *locked(&rig.host.config) = r#"{"tick_ms":20,"together_seconds":0}"#.to_owned();
    // What was there before the host served is not told as news.
    rig.tool("s0", None, "ask_add", r#"{"title":"Old"}"#);
    let before = locked(&rig.host.waiting).len();
    AsksService.serving(rig.context.clone(), &NoReach).unwrap();

    // Another program writes to the same database, past the service.
    let asks = canoa_asks::store::Asks::open(&rig.host.state_dir("asks").unwrap()).unwrap();
    let who = canoa_asks::tools::Who {
        session: "ext:1".to_owned(),
        workspace: String::new(),
        agent: None,
    };
    let config = canoa_asks::config::Config::default();
    let add = ToolCall::new("ask_add", r#"{"title":"From outside"}"#);
    let done = canoa_asks::tools::run(&asks, &config, &who, &add, later());
    let id = done.added.expect("added");

    let end = std::time::Instant::now() + std::time::Duration::from_secs(30);
    while locked(&rig.host.waiting).len() == before {
        assert!(std::time::Instant::now() < end);
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    std::thread::sleep(std::time::Duration::from_millis(100));
    let waiting = locked(&rig.host.waiting);
    let news: Vec<&str> = waiting[before..]
        .iter()
        .map(|each| each.item.as_str())
        .collect();
    assert_eq!(news, [id.as_str()], "told once, and the old one not at all");
    assert_eq!(waiting[before].session, "ext:1");
    drop(waiting);
    let pushed: Vec<String> = locked(&rig.host.pushed)
        .iter()
        .filter(|(_, params)| params.contains(&format!("\"{id}\"")))
        .map(|(method, _)| method.clone())
        .collect();
    assert_eq!(pushed, ["asks/changed"]);
}

#[test]
fn a_new_ask_is_reported_as_waiting_and_taken_back_once_it_no_longer_does() {
    let rig = Rig::new();
    let work = rig.folder("work");
    rig.tool("s1", Some(&work), "ask_add", ADD);
    rig.tool("s1", Some(&work), "ask_add", r#"{"title":"Again"}"#);
    // Only a new ask is reported: reading, listing and changing one are not.
    rig.tool("s1", Some(&work), "ask_read", r#"{"id":"a1"}"#);
    rig.tool("s1", Some(&work), "ask_list", "{}");
    rig.tool(
        "s1",
        Some(&work),
        "ask_update",
        r#"{"id":"a1","revision":1,"say":"Still so"}"#,
    );
    {
        let waiting = locked(&rig.host.waiting);
        let items: Vec<&str> = waiting.iter().map(|each| each.item.as_str()).collect();
        assert_eq!(items, ["a1", "a2"]);
        assert_eq!(waiting[0].event, "ask");
        assert_eq!(waiting[0].session, "s1");
        assert_eq!(waiting[0].open.as_deref(), Some("ask=a1"));
        assert_eq!(waiting[0].quiet_ms, 30_000);
    }
    assert!(locked(&rig.host.over).is_empty());

    rig.tool(
        "s1",
        Some(&work),
        "ask_withdraw",
        r#"{"id":"a2","revision":1,"reason":"No need"}"#,
    );
    rig.person("answer", r#"{"id":"a1","revision":2,"choices":["1"]}"#)
        .unwrap();
    let over = locked(&rig.host.over).clone();
    assert_eq!(
        over,
        [
            ("ask".to_owned(), "a2".to_owned()),
            ("ask".to_owned(), "a1".to_owned())
        ]
    );
}

#[test]
fn confirm_touches_only_the_exact_rows_and_revisions_its_claim_took() {
    let rig = Rig::new();
    let work = rig.folder("work");
    let id1 = rig.tool("s1", Some(&work), "ask_add", ADD).id();
    let id2 = rig.tool("s1", Some(&work), "ask_add", ADD).id();
    rig.answer(&id1);

    let asks = Asks::open(&rig.host.state_dir("asks").unwrap()).unwrap();
    let (claim1, claimed) = asks.claim(Some("agent"), "s1", 10_000).unwrap();
    assert_eq!(claimed.len(), 1);
    assert_eq!(claimed[0].id(), id1);

    // Simulate a second process computing the same claim number for a second ask in the same session.
    rig.answer(&id2);
    asks.change(&id2, |ask| {
        let mut next = ask.clone();
        next.sending = canoa_asks::model::Sending::InFlight;
        next.sending_rev = ask.person_rev;
        next.claim = claim1;
        next.revision += 1;
        Ok(next)
    })
    .unwrap();

    // Confirming with the wrong agent touches nothing.
    assert!(
        asks.confirm(Some("other"), "s1", claim1, 10_004)
            .unwrap()
            .is_empty()
    );
    assert_eq!(rig.ask_now(&id1)["delivery"], "sending");

    // Confirming claim1 must only touch id1, never id2.
    asks.confirm(Some("agent"), "s1", claim1, 10_005).unwrap();
    assert_eq!(rig.ask_now(&id1)["state"], "delivered");
    assert_eq!(rig.ask_now(&id2)["state"], "answered");
    assert_eq!(rig.ask_now(&id2)["delivery"], "sending");
}

#[test]
fn asks_continue_opens_a_session_only_when_there_is_an_answer_to_deliver() {
    let rig = Rig::new();
    let work = rig.folder("work");
    let id = rig.tool("s1", Some(&work), "ask_add", ADD).id();
    rig.seat("s1", SessionStatus::at(Seat::Closed));

    // Unanswered open ask: continue must refuse without opening the session.
    assert!(
        rig.person("continue", &format!(r#"{{"id":"{id}"}}"#))
            .is_err()
    );
    assert!(
        locked(&rig.host.opened).is_empty(),
        "open ask must not open closed session"
    );

    // Deliver the answer, then close the session again: settled ask must not reopen it.
    rig.answer(&id);
    rig.seat("s1", SessionStatus::at(Seat::Open));
    rig.step("{}", later());
    assert_eq!(rig.ask_now(&id)["state"], "delivered");
    rig.seat("s1", SessionStatus::at(Seat::Closed));
    locked(&rig.host.opened).clear();
    assert!(
        rig.person("continue", &format!(r#"{{"id":"{id}"}}"#))
            .is_err()
    );
    assert!(
        locked(&rig.host.opened).is_empty(),
        "settled ask must not open closed session"
    );
}

#[test]
fn starting_host_leaves_a_fresh_external_claim_alone() {
    let rig = Rig::new();
    let asks = Asks::open(&rig.host.state_dir("asks").unwrap()).unwrap();
    // External ask (no host agent), answered and just claimed by a live outside process.
    let call = ToolCall::new("ask_add", ADD).in_session(Some("ext:live".to_owned()), Vec::new());
    let who = canoa_asks::tools::Who {
        session: "ext:live".to_owned(),
        workspace: String::new(),
        agent: None,
    };
    let config = Config::default();
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as i64;
    let added = canoa_asks::tools::run(&asks, &config, &who, &call, now);
    let id = added.added.expect("added id");
    rig.answer(&id);

    let (claim, claimed) = asks.take_told(None, "ext:live", now).unwrap();
    assert_eq!(claimed.len(), 1);

    // Standing host starts immediately afterward: it must leave the fresh external claim in flight.
    AsksService.serving(rig.context.clone(), &NoReach).unwrap();
    assert_eq!(rig.ask_now(&id)["delivery"], "sending");

    // The live outside process finishes writing and confirms.
    let confirmed = asks.confirm(None, "ext:live", claim, now + 5).unwrap();
    assert_eq!(confirmed.len(), 1);
    assert_eq!(rig.ask_now(&id)["delivery"], "given");
    assert_eq!(rig.ask_now(&id)["state"], "delivered");
}

#[test]
fn worker_retries_after_a_storage_error_at_startup() {
    let rig = Rig::new();
    *locked(&rig.host.config) = r#"{"tick_ms":20,"together_seconds":0}"#.to_owned();
    let dir = rig.host.state_dir("asks").unwrap();
    std::fs::create_dir_all(&dir).unwrap();
    let db_path = dir.join(canoa_asks::store::FILE);
    std::fs::write(&db_path, b"not a sqlite database").unwrap();

    // Startup sees a broken store file; worker must still start and retry later.
    AsksService.serving(rig.context.clone(), &NoReach).unwrap();

    // Replace the broken file with a valid store holding an answered ask for an open session.
    std::fs::remove_file(&db_path).unwrap();
    rig.seat("s1", SessionStatus::at(Seat::Open));
    let id = rig.answered("s1");

    let end = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while rig.ask_now(&id)["delivery"] != "given" {
        assert!(
            std::time::Instant::now() < end,
            "worker never retried after startup storage error: {}",
            rig.ask_now(&id)
        );
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
}

#[test]
fn written_surfaces_a_storage_error_when_receipt_cannot_be_recorded() {
    let rig = Rig::new();
    let id = rig.answered("s1");
    let (_, receipt) = rig.unwritten("s1", None, "ask_list", "{}");
    let receipt = receipt.expect("receipt");
    assert_eq!(rig.ask_now(&id)["delivery"], "sending");

    *locked(&rig.host.fail_state_dir) = Some("disk full".to_owned());
    let err = AsksService.written(rig.context.clone(), receipt, true, &NoReach);
    assert!(
        err.is_err(),
        "storage failure recording receipt must not be swallowed"
    );
}

#[test]
fn claims_at_the_same_millisecond_get_distinct_database_ids() {
    let rig = Rig::new();
    let work = rig.folder("work");
    let id1 = rig.tool("s1", Some(&work), "ask_add", ADD).id();
    let id2 = rig.tool("s1", Some(&work), "ask_add", ADD).id();
    rig.answer(&id1);
    let asks = Asks::open(&rig.host.state_dir("asks").unwrap()).unwrap();
    let (claim1, taken1) = asks.claim(Some("agent"), "s1", 50_000).unwrap();
    assert_eq!(taken1.len(), 1);
    rig.answer(&id2);
    let (claim2, taken2) = asks.claim(Some("agent"), "s1", 50_000).unwrap();
    assert_eq!(taken2.len(), 1);
    assert_ne!(claim1, claim2);
    assert!(claim2 > claim1);
    // Confirming claim1 does not touch claim2's ask.
    asks.confirm(Some("agent"), "s1", claim1, 50_001).unwrap();
    assert_eq!(rig.ask_now(&id1)["state"], "delivered");
    assert_eq!(rig.ask_now(&id2)["delivery"], "sending");
    // Unconfirming claim2 leaves id2 not_confirmed, never waiting.
    asks.unconfirm(Some("agent"), "s1", claim2, 50_002).unwrap();
    assert_eq!(rig.ask_now(&id2)["delivery"], "not_confirmed");
}

#[test]
fn stale_external_claim_is_recovered_to_not_confirmed_and_never_auto_resent() {
    let rig = Rig::new();
    let asks = Asks::open(&rig.host.state_dir("asks").unwrap()).unwrap();
    let call = ToolCall::new("ask_add", ADD).in_session(Some("ext:stale".to_owned()), Vec::new());
    let who = canoa_asks::tools::Who {
        session: "ext:stale".to_owned(),
        workspace: String::new(),
        agent: None,
    };
    let added = canoa_asks::tools::run(&asks, &Config::default(), &who, &call, 1_000);
    let id = added.added.expect("id");
    rig.answer(&id);

    let (claim, claimed) = asks.take_told(None, "ext:stale", 1_000).unwrap();
    assert_eq!(claimed.len(), 1);

    // Before the grace window passes, recovery leaves the external claim alone.
    let almost = 1_000 + canoa_asks::store::EXTERNAL_CLAIM_STALE_MS - 1;
    let before = asks.recover(almost, almost).unwrap();
    assert_eq!(before, 0);
    assert_eq!(rig.ask_now(&id)["delivery"], "sending");

    // Once stale, recovery marks it not_confirmed (never waiting) and retires the claim.
    let stale = 1_000 + canoa_asks::store::EXTERNAL_CLAIM_STALE_MS;
    let expired = asks.recover(stale, stale).unwrap();
    assert_eq!(expired, 1);
    assert_eq!(rig.ask_now(&id)["delivery"], "not_confirmed");
    // A late confirmation for the retired claim touches nothing.
    assert!(
        asks.confirm(None, "ext:stale", claim, 99_000)
            .unwrap()
            .is_empty()
    );
    assert_eq!(rig.ask_now(&id)["delivery"], "not_confirmed");
}

#[test]
fn migration_from_schema_v1_preserves_asks_and_recovers_legacy_in_flight() {
    use canoa_asks::model::{Ask, Author, Choice, Followup, Kind, Pick, Sending, State};
    use coqui_db::records::{RecordSchema, Store as Records, Table};
    use coqui_db::{Database, Location};

    let dir = std::env::temp_dir().join(format!(
        "canoa-asks-v1-mig-{}-{}",
        std::process::id(),
        FOLDERS.fetch_add(1, Ordering::SeqCst)
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();

    // Create a genuine schema-v1 database matching the original single-table layout.
    let v1_table = Table::new::<Ask>("asks")
        .assigned_key_field("n")
        .index(&["session"])
        .index(&["workspace"]);
    let v1_schema = RecordSchema::builder("canoa_asks", 1)
        .table(&v1_table)
        .build()
        .unwrap();
    let db = Database::builder(Location::file(&dir.join(canoa_asks::store::FILE)))
        .open()
        .unwrap();
    let records = Records::with_database(db, &v1_schema).unwrap();
    let make_ask = |title: &str, state: State, sending: Sending| Ask {
        n: 0,
        title: title.to_owned(),
        details: "Keep these details.".to_owned(),
        kind: Kind::Question,
        choices: vec![Choice {
            id: "1".to_owned(),
            label: "Yes".to_owned(),
            detail: None,
            recommended: true,
        }],
        multiple: false,
        meanwhile: Some("Proceeding".to_owned()),
        needed_by: Some("release".to_owned()),
        references: vec!["src/lib.rs".to_owned()],
        session: "s1".to_owned(),
        workspace: "/work".to_owned(),
        state,
        later_until_ms: None,
        created_ms: 100,
        updated_ms: 200,
        revision: 2,
        answer: (state == State::Answered).then(|| Pick {
            at_ms: 150,
            choices: vec!["1".to_owned()],
            text: Some("Approved".to_owned()),
        }),
        thread: vec![Followup {
            at_ms: 180,
            by: Author::Person,
            text: "Follow up line".to_owned(),
        }],
        reason: None,
        person_rev: if state == State::Answered { 2 } else { 0 },
        told_rev: 0,
        told_ms: None,
        told_thread: 0,
        agent: Some("claude".to_owned()),
        person_ms: 150,
        sending,
        sending_rev: if sending == Sending::InFlight { 2 } else { 0 },
        sending_thread: 0,
        claim: if sending == Sending::InFlight {
            1700000001
        } else {
            0
        },
        held: None,
        held_until_ms: None,
    };
    records
        .write(|tx| {
            tx.insert_assigned(&v1_table, &make_ask("Open one", State::Open, Sending::Idle))?;
            tx.insert_assigned(
                &v1_table,
                &make_ask("Answered one", State::Answered, Sending::Idle),
            )?;
            tx.insert_assigned(
                &v1_table,
                &make_ask("Legacy in flight", State::Answered, Sending::InFlight),
            )?;
            Ok::<_, coqui_db::Error>(())
        })
        .unwrap();
    drop(records);

    // Reopen through the current store: upgrades cleanly and keeps every row and thread line.
    let asks = Asks::open(&dir).unwrap();
    let all = asks.all().unwrap();
    assert_eq!(all.len(), 3);
    let a2 = asks.get("a2").unwrap().expect("a2 preserved");
    assert_eq!(a2.title, "Answered one");
    assert_eq!(
        a2.answer.as_ref().unwrap().text.as_deref(),
        Some("Approved")
    );
    assert_eq!(a2.thread.len(), 1);
    assert_eq!(a2.thread[0].text, "Follow up line");

    // Startup recovery marks the legacy v1 in-flight ask not_confirmed without losing it.
    assert_eq!(asks.recover(500, 500).unwrap(), 1);
    let a3 = asks.get("a3").unwrap().expect("a3 preserved");
    assert_eq!(a3.sending, Sending::NotConfirmed);

    // New asks continue the assigned key sequence and new claims work on migrated rows.
    let (claim, claimed) = asks.claim(Some("claude"), "s1", 600).unwrap();
    assert!(claim > 0);
    assert_eq!(claimed.len(), 1);
    assert_eq!(claimed[0].id(), "a2");
    asks.confirm(Some("claude"), "s1", claim, 601).unwrap();
    assert_eq!(asks.get("a2").unwrap().unwrap().state, State::Delivered);

    drop(asks);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn two_agents_with_the_same_session_id_in_different_workspaces_stay_separate() {
    let rig = Rig::new();
    let work_a = rig.folder("work_a");
    let work_b = rig.folder("work_b");

    let id_a = rig
        .tool_as(Some("claude"), "s1", Some(&work_a), "ask_add", ADD)
        .id();

    // Another agent with the exact same session id in a different folder sees nothing and cannot read or change it.
    let list_b = rig.tool_as(Some("codex"), "s1", Some(&work_b), "ask_list", "{}");
    assert_eq!(
        list_b.body["total"], 0,
        "must not list another agent's ask: {}",
        list_b.body
    );
    let read_b = rig.tool_as(
        Some("codex"),
        "s1",
        Some(&work_b),
        "ask_read",
        &format!(r#"{{"id":"{id_a}"}}"#),
    );
    assert!(
        read_b.error && read_b.body["error"] == "not_found",
        "{}",
        read_b.body
    );
    let update_b = rig.tool_as(
        Some("codex"),
        "s1",
        Some(&work_b),
        "ask_update",
        &format!(r#"{{"id":"{id_a}","revision":1,"title":"Hijacked"}}"#),
    );
    assert!(
        update_b.error && update_b.body["error"] == "not_found",
        "{}",
        update_b.body
    );

    // Answering claude's ask must not be claimed or consumed by codex with the same session id.
    rig.answer(&id_a);
    let poll_b = rig.tool_as(Some("codex"), "s1", Some(&work_b), "ask_list", "{}");
    assert!(
        poll_b.told().is_empty(),
        "codex must not consume claude's answer: {}",
        poll_b.body
    );
    let poll_a = rig.tool_as(Some("claude"), "s1", Some(&work_a), "ask_list", "{}");
    assert_eq!(poll_a.told().len(), 1);
    assert_eq!(poll_a.told()[0]["id"], id_a);

    // Delivery separates turns by (agent, session), never merging two agents' asks into one turn.
    let id_a2 = rig
        .tool_as(Some("claude"), "s1", Some(&work_a), "ask_add", ADD)
        .id();
    let id_b2 = rig
        .tool_as(Some("codex"), "s1", Some(&work_b), "ask_add", ADD)
        .id();
    rig.answer(&id_a2);
    rig.answer(&id_b2);
    rig.seat("s1", SessionStatus::at(Seat::Open));
    rig.step("{}", later());
    let turns = rig.turns();
    assert_eq!(turns.len(), 2, "each agent gets its own turn: {turns:?}");
    let by_agent: BTreeMap<String, Vec<String>> = turns
        .into_iter()
        .map(|(agent, _, turn)| (agent, turn.refs))
        .collect();
    assert_eq!(by_agent.get("claude"), Some(&vec![id_a2]));
    assert_eq!(by_agent.get("codex"), Some(&vec![id_b2]));

    // Another session of the SAME workspace can still take over an open ask and receive its answer.
    let id_take = rig
        .tool_as(Some("claude"), "s1", Some(&work_a), "ask_add", ADD)
        .id();
    let taken = rig.tool_as(
        None,
        "ext:work_a",
        Some(&work_a),
        "ask_update",
        &format!(r#"{{"id":"{id_take}","revision":1,"say":"Taking over"}}"#),
    );
    assert!(!taken.error, "{}", taken.body);
    assert!(taken.body["ask"]["agent"].is_null());
    assert_eq!(taken.body["ask"]["session"], "ext:work_a");
    rig.answer(&id_take);
    assert!(
        rig.tool_as(Some("claude"), "s1", Some(&work_a), "ask_list", "{}")
            .told()
            .is_empty()
    );
    let got = rig.tool_as(None, "ext:work_a", Some(&work_a), "ask_list", "{}");
    assert_eq!(got.told().len(), 1);
    assert_eq!(got.told()[0]["id"], id_take);
}

#[test]
fn a_late_startup_recovery_leaves_what_this_host_is_sending() {
    let rig = Rig::new();
    *locked(&rig.host.config) = r#"{"tick_ms":500,"continue":false}"#.to_owned();
    let dir = rig.host.state_dir("asks").unwrap();
    std::fs::create_dir_all(&dir).unwrap();
    let db_path = dir.join(canoa_asks::store::FILE);
    std::fs::write(&db_path, b"not a sqlite database").unwrap();
    AsksService.serving(rig.context.clone(), &NoReach).unwrap();
    // Long enough for the worker's first try to have failed, short of its next.
    std::thread::sleep(std::time::Duration::from_millis(150));
    std::fs::remove_file(&db_path).unwrap();

    // This host sends an answer before the worker's next try at its start.
    let id = rig.answered("s1");
    let (_, receipt) = rig.unwritten("s1", None, "ask_list", "{}");
    assert_eq!(rig.ask_now(&id)["delivery"], "sending");

    std::thread::sleep(std::time::Duration::from_millis(1500));
    assert_eq!(rig.ask_now(&id)["delivery"], "sending");
    rig.written(receipt.expect("receipt"), true);
    assert_eq!(rig.ask_now(&id)["delivery"], "given");
}

#[test]
fn an_ask_taken_over_while_its_answer_is_on_the_way_is_given_once() {
    let rig = Rig::new();
    let work = rig.folder("work");
    let id = rig.tool("s1", Some(&work), "ask_add", ADD).id();
    rig.person(
        "reply",
        &format!(r#"{{"id":"{id}","revision":1,"text":"Which one?"}}"#),
    )
    .unwrap();
    let (first, receipt) = rig.unwritten("s1", Some(&work), "ask_list", "{}");
    assert_eq!(first.told().len(), 1);

    // Another conversation of the folder takes the ask over before the result is written.
    let revision = rig.ask_now(&id)["revision"].clone();
    let taken = rig.tool(
        "s2",
        Some(&work),
        "ask_update",
        &format!(r#"{{"id":"{id}","revision":{revision},"say":"Mine now"}}"#),
    );
    assert!(!taken.error, "{}", taken.body);
    assert!(taken.told().is_empty(), "{}", taken.body);

    rig.written(receipt.expect("receipt"), true);
    assert_eq!(rig.ask_now(&id)["delivery"], "given");
    assert!(
        rig.tool("s2", Some(&work), "ask_list", "{}")
            .told()
            .is_empty()
    );
}

#[test]
fn list_omits_thread_and_read_loads_it() {
    let rig = Rig::new();
    let work = rig.folder("work");
    let id = rig.tool("s1", Some(&work), "ask_add", ADD).id();
    rig.person(
        "reply",
        &format!(r#"{{"id":"{id}","revision":1,"text":"Follow-up one"}}"#),
    )
    .unwrap();
    rig.tool(
        "s1",
        Some(&work),
        "ask_update",
        &format!(r#"{{"id":"{id}","revision":2,"say":"Agent answer"}}"#),
    );

    // Person list omits thread lines and reports how many exist so the client loads them when opened.
    let listed = rig.person("list", "{}").unwrap();
    assert_eq!(listed["asks"].as_array().unwrap().len(), 1);
    assert!(
        listed["asks"][0]["thread"].as_array().unwrap().is_empty(),
        "list should not carry full thread: {listed}"
    );
    assert_eq!(listed["asks"][0]["thread_count"], 2, "{listed}");

    // Opening the ask via asks/read loads the full thread in order.
    let full = rig.ask_now(&id);
    assert_eq!(full["thread_count"], 2, "{full}");
    let thread = full["thread"].as_array().unwrap();
    assert_eq!(thread.len(), 2, "{full}");
    assert_eq!(thread[0]["text"], "Follow-up one");
    assert_eq!(thread[1]["text"], "Agent answer");
}
