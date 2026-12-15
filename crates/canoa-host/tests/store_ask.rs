//! A question a program install asks, over the control channel: the job holds the question in its row, with the public half of a key
//! made for it, and waits with no link following it until `store/job_answer` (from any link) gives it its answer sealed to that key,
//! so a typed secret is in no line the link carried; the install then receives it. A secret sent as text is refused, and a cancel
//! while it waits ends the job. The store is a made-up program under a made-up publisher.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "tests name what they use from std"
)]

mod linked;
mod sealed;
mod support;

use canoa::reach::HostReach;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use canoa::store::engine::Engine;
use canoa::store::{
    ApplyOutcome, ApplyRequest, InstallPrompter, InstallTools, ProgramQuery, ProgramReport,
    ProgramStore, StoreInfo, StoreSettings,
};
use canoa_host::store::contract::{Fixture, Variant, WorldTransport};
use canoa_host::store::echo::{EchoFixture, EchoRecipe};
use canoa_host::store::programs::{Options, Programs};
use canoa_host::store::shelf::Shelf;
use canoa_host::{Config, Home, Link, ServeOptions, Serving};
use coqui_acp_api::guatiao::library::{Object, ProviderError, Registry};
use coqui_acp_api::guatiao::{Alloc, Value as Gv};
use coqui_acp_api::{LoginForm, ProcessSpawner};
use sealed::{App, Typed, found_in};
use serde_json::{Value, json};
use support::{Scratch, example, host_binary, quoted};

/// What each install was given when it asked, as `user=… token=…`.
static GIVEN: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// The echo store, but its install asks the person for a login first and refuses to go on without it.
#[derive(coqui_acp_api::guatiao::Provider, Debug)]
#[provider(
    canoa::store::ProgramStore,
    id = "asking_store",
    config = canoa::store::StoreSettings,
    new = AskingStore::unconfigured,
    crate = ::coqui_acp_api::guatiao
)]
pub struct AskingStore {
    engine: Engine<EchoRecipe>,
}

impl AskingStore {
    fn unconfigured() -> Self {
        Self::from(StoreSettings::default())
    }
}

impl From<StoreSettings> for AskingStore {
    fn from(settings: StoreSettings) -> Self {
        Self {
            engine: Engine::new(EchoRecipe, settings),
        }
    }
}

impl ProgramStore for AskingStore {
    fn describe(&self) -> Result<StoreInfo, ProviderError> {
        self.engine.describe()
    }

    fn program(
        &self,
        query: ProgramQuery,
        spawner: Object<dyn ProcessSpawner>,
        tools: Object<dyn InstallTools>,
        _reach: &dyn HostReach,
    ) -> Result<ProgramReport, ProviderError> {
        self.engine.program(&query, &spawner, &tools)
    }

    fn latest(
        &self,
        query: canoa::store::LatestQuery,
        tools: Object<dyn InstallTools>,
        _reach: &dyn HostReach,
    ) -> Result<canoa::store::LatestReport, ProviderError> {
        self.engine.latest(&query, &tools)
    }

    fn plan(
        &self,
        request: canoa::store::PlanRequest,
        tools: Object<dyn InstallTools>,
        _reach: &dyn HostReach,
    ) -> Result<canoa::store::InstallPlan, ProviderError> {
        self.engine.plan(&request, &tools)
    }

    fn apply(
        &self,
        request: ApplyRequest,
        spawner: Object<dyn ProcessSpawner>,
        tools: Object<dyn InstallTools>,
        prompter: Object<dyn InstallPrompter>,
        _reach: &dyn HostReach,
    ) -> Result<ApplyOutcome, ProviderError> {
        let schema = json!({
            "type": "object",
            "required": ["token"],
            "properties": {
                "user": {"type": "string", "title": "User name"},
                "token": {"type": "string", "title": "Token", "writeOnly": true, "x-sensitive": true},
            },
        });
        let schema: Gv = guatiao_serde::adapt::to_value_in(&schema, Alloc::rust()).expect("schema");
        let answer = prompter.ask(LoginForm::new("Registry login", schema))?;
        let user = guatiao_serde::Serializable::from(&answer.values);
        let user = serde_json::to_value(user).unwrap_or(Value::Null);
        let token = answer
            .secrets
            .expose()
            .get("token")
            .unwrap_or("")
            .to_owned();
        GIVEN.lock().expect("not poisoned").push(format!(
            "user={} token={token}",
            user["user"].as_str().unwrap_or("")
        ));
        self.engine.apply(&request, &spawner, &tools, &prompter)
    }
}

coqui_acp_api::guatiao::local_providers!(
    id = "asking-stores",
    version = "0.0.0",
    providers = [AskingStore]
);

fn registry() -> Arc<Registry> {
    let mut registry = Registry::new("test", "0.0.0");
    registry
        .register_local("test", library)
        .expect("registered");
    Arc::new(registry)
}

fn programs(root: PathBuf, home: PathBuf) -> Programs {
    let fixture = EchoFixture {
        standin: example("version_standin", false),
        archive: false,
    };
    let transport = WorldTransport::new(fixture.world(Variant::Normal));
    let mut options = Options::default();
    options.home = Some(home);
    options.watch_registry = false;
    options.settle = Duration::from_millis(100);
    options.policy = std::sync::Arc::new(
        canoa::policy::Policy::shipped().without(canoa::policy::Fact::InstallElevated),
    );
    options.environment = {
        let mut env = coqui_acp_api::Environment::new();
        for name in ["PATH", "Path", "SystemRoot"] {
            if let Ok(value) = std::env::var(name) {
                env.insert(name, value);
            }
        }
        env
    };
    Programs::new(Shelf::unchecked(root), registry())
        .transport(transport)
        .options(options)
}

/// A host serving the asking store, until the test ends; `test` gets the way into its control channel.
fn hosted(test: impl FnOnce(&canoa_host::Local, &[u8])) {
    let scratch = Scratch::new();
    let home = Home::at(scratch.0.join("home"));
    let _lock = home.lock("a test").expect("a free home");
    std::fs::create_dir_all(scratch.0.join("user")).expect("a home for the installs");
    let config = Config::from_str_in(
        &format!(
            "[host.agents.fixture]\nprogram = {}\n",
            quoted(&example("stdio_agent", false).to_string_lossy())
        ),
        &scratch.0,
    )
    .expect("parses");
    let identity = home.identity(Some(support::method())).expect("an identity");
    let options = ServeOptions::new(host_binary())
        .with_programs(
            Arc::new(programs(scratch.0.join("programs"), scratch.0.join("user"))),
            vec!["asking_store".to_owned()],
        )
        .with_state_dir(home.dir());
    let serving = Serving::bind(&config, identity, home.store().expect("a store"), &options)
        .expect("it binds");
    let (local, stopper) = (serving.local(), serving.stopper());
    let run = std::thread::spawn(move || serving.run());
    let secret = local.link_secret().expect("the host minted a secret");
    test(&local, &secret[..]);
    stopper.stop();
    run.join().expect("run returned");
}

fn call(link: &Link, id: u64, method: &str, params: Value) -> Result<Value, String> {
    linked::ask(link, id, method, params).map(|(result, _)| result)
}

/// The job `id` once it is `state`, read from the host the way a client that connected later would.
fn job_in(link: &Link, id: &str, state: &str) -> Value {
    let by = Instant::now() + Duration::from_secs(20);
    let mut n = 1000;
    loop {
        n += 1;
        let listed = call(link, n, "store/jobs", json!({})).expect("the jobs");
        if let Some(job) = listed["jobs"]
            .as_array()
            .and_then(|jobs| jobs.iter().find(|job| job["id"] == id))
            && job["state"] == state
        {
            return job.clone();
        }
        assert!(Instant::now() < by, "{id} did not reach {state}: {listed}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn queued(link: &Link, id: u64) -> String {
    let plan = call(
        link,
        id,
        "store/plan",
        json!({"provider": "asking_store", "action": "install", "version": "1.0.0"}),
    )
    .expect("a plan");
    let job = call(
        link,
        id + 1,
        "store/queue",
        json!({"provider": "asking_store", "plan": plan}),
    )
    .expect("queued");
    job["job"]["id"].as_str().expect("a job id").to_owned()
}

const CANARY: &str = "tok-JOB-CANARY/+=q9\"\\z-0123456789";

#[test]
fn a_queued_install_that_asks_waits_with_its_question_and_a_sealed_answer_from_another_link_resumes_it()
 {
    hosted(|local, secret| {
        let link = local.open("@control").expect("a link");
        let id = queued(&link, 1);
        // Nobody follows the job, and the first link goes away.
        link.close();
        let other = local.open("@control").expect("a new link");
        let waiting = job_in(&other, &id, "waiting");
        assert_eq!(waiting["question"]["title"], "Registry login", "{waiting}");
        assert!(
            waiting["question"]["schema"]["properties"]["token"].is_object(),
            "{waiting}"
        );
        assert_eq!(
            waiting["question"]["sealing"]["sessionId"], "store:asking_store",
            "{waiting}"
        );

        let app = App::new(secret);
        let reply = app
            .answer(
                &waiting["question"]["sealing"],
                &Typed::Fills(&[("user", "ada"), ("token", CANARY)]),
            )
            .expect("the person answers");
        let request = json!({"id": id, "answer": {"sealed": reply}});
        let answered = call(&other, 20, "store/job_answer", request.clone()).expect("answered");
        assert_eq!(answered["job"]["state"], "running", "{answered}");
        let done = job_in(&other, &id, "done");
        assert_eq!(done["result"]["applied"], true, "{done}");
        assert!(
            GIVEN
                .lock()
                .expect("not poisoned")
                .contains(&format!("user=ada token={CANARY}")),
            "the install was given the answer"
        );
        // What the link carried held the secret only sealed.
        let places = vec![
            (
                "the waiting row".to_owned(),
                waiting.to_string().into_bytes(),
            ),
            ("the answer".to_owned(), request.to_string().into_bytes()),
            (
                "the answer's reply".to_owned(),
                answered.to_string().into_bytes(),
            ),
            ("the ended row".to_owned(), done.to_string().into_bytes()),
        ];
        let hits = found_in(CANARY, &places);
        assert!(hits.is_empty(), "{hits:?}");
    });
}

#[test]
fn a_secret_sent_as_text_is_refused_and_the_install_goes_on_waiting() {
    hosted(|local, _| {
        let link = local.open("@control").expect("a link");
        let id = queued(&link, 1);
        job_in(&link, &id, "waiting");
        let refused = call(
            &link,
            20,
            "store/job_answer",
            json!({"id": id, "answer": {"values": {"user": "ada"}, "secrets": {"token": "plain-CANARY"}}}),
        )
        .expect_err("a secret as text");
        assert!(refused.contains("-32602"), "{refused}");
        assert!(!refused.contains("plain-CANARY"), "{refused}");
        let still = job_in(&link, &id, "waiting");
        assert!(still["question"]["sealing"].is_object(), "{still}");
        assert!(
            !GIVEN
                .lock()
                .expect("not poisoned")
                .iter()
                .any(|line| line.contains("plain-CANARY")),
            "the install was given nothing"
        );
    });
}

#[test]
fn a_cancel_while_the_install_waits_at_its_question_ends_it_and_its_key() {
    hosted(|local, _| {
        let link = local.open("@control").expect("a link");
        let id = queued(&link, 1);
        job_in(&link, &id, "waiting");
        let stopped = call(&link, 30, "store/job_cancel", json!({"id": id})).expect("cancelled");
        assert_eq!(stopped["job"]["id"], id.as_str(), "{stopped}");
        let ended = job_in(&link, &id, "cancelled");
        assert!(ended["question"].is_null(), "{ended}");
        let refused = call(
            &link,
            31,
            "store/job_answer",
            json!({"id": id, "answer": {}}),
        )
        .expect_err("nothing to answer");
        assert!(refused.contains("-32002"), "{refused}");
    });
}
