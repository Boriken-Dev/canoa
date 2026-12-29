#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "tests name what they use from std"
)]

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::store_jobs::{Jobs, KEPT_ENDED, Run, Spec, Tell, Watch};
use super::store_rows::{Applied, JobView};
use super::{BAD_PARAMS, NOT_FOUND, REFUSED};
use crate::store::programs::{Event, Sink};

fn spec(name: &str) -> Spec {
    Spec {
        owner: "owner".to_owned(),
        provider: format!("{name}_store"),
        program: name.to_owned(),
        title: name.to_owned(),
        action: "install".to_owned(),
        version: Some("1.0.0".to_owned()),
    }
}

/// A job that ends when `gate` is sent to (or dropped), recording its name as it starts.
fn gated(name: &'static str, started: &Arc<Mutex<Vec<&'static str>>>) -> (Run, mpsc::Sender<()>) {
    let (open, gate) = mpsc::channel::<()>();
    let started = Arc::clone(started);
    let run: Run = Box::new(move |_, _| {
        started.lock().expect("not poisoned").push(name);
        let _ = gate.recv();
        Ok(applied(Some("1.0.0")))
    });
    (run, open)
}

/// What a job's row says on the wire.
fn wire(row: &JobView) -> Value {
    serde_json::to_value(row).expect("a row is JSON")
}

/// What an install that went through says.
fn applied(version: Option<&str>) -> Applied {
    Applied {
        applied: version.is_some(),
        version: version.map(str::to_owned),
        dir: None,
        lines: None,
        job: None,
    }
}

fn state(jobs: &Jobs, id: &str) -> String {
    jobs.rows()
        .iter()
        .find(|row| row.id == id)
        .map(|row| wire(row)["state"].as_str().unwrap_or_default().to_owned())
        .unwrap_or_default()
}

fn until(jobs: &Jobs, id: &str, wanted: &str) {
    let by = Instant::now() + Duration::from_secs(10);
    while state(jobs, id) != wanted {
        assert!(
            Instant::now() < by,
            "{id} is {:?}, not {wanted}",
            state(jobs, id)
        );
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn id(row: &JobView) -> String {
    row.id.clone()
}

#[test]
fn a_second_job_waits_for_the_first_and_they_run_in_the_order_they_came() {
    let jobs = Arc::new(Jobs::default());
    let started = Arc::new(Mutex::new(Vec::new()));
    let (first, open_first) = gated("first", &started);
    let (second, open_second) = gated("second", &started);
    let one = id(&jobs.submit(spec("one"), first, None));
    let two = id(&jobs.submit(spec("two"), second, None));
    until(&jobs, &one, "running");
    assert_eq!(state(&jobs, &two), "queued", "one at a time");
    assert_eq!(*started.lock().expect("not poisoned"), ["first"]);
    open_first.send(()).expect("the first is waiting");
    until(&jobs, &one, "done");
    until(&jobs, &two, "running");
    open_second.send(()).expect("the second is waiting");
    until(&jobs, &two, "done");
    assert_eq!(*started.lock().expect("not poisoned"), ["first", "second"]);
    let rows: Vec<Value> = jobs.rows().iter().map(wire).collect();
    assert_eq!(rows[0]["result"]["version"], "1.0.0", "{rows:?}");
    assert_eq!(rows[1]["program"], "two");
}

#[test]
fn a_queued_job_is_dropped_by_a_cancel_and_never_runs_and_its_link_hears_it() {
    let jobs = Arc::new(Jobs::default());
    let started = Arc::new(Mutex::new(Vec::new()));
    let (first, open_first) = gated("first", &started);
    let ran = Arc::new(AtomicBool::new(false));
    let queued: Run = {
        let ran = Arc::clone(&ran);
        Box::new(move |_, _| {
            ran.store(true, Ordering::SeqCst);
            Ok(applied(None))
        })
    };
    let one = id(&jobs.submit(spec("one"), first, None));
    let (link, hears) = mpsc::channel();
    let two = id(&jobs.submit(spec("two"), queued, Some(link)));
    until(&jobs, &one, "running");

    let row = wire(&jobs.cancel(&two).expect("a queued job is cancelled"));
    assert_eq!(row["state"], "cancelled", "{row}");
    assert!(
        matches!(
            hears.recv_timeout(Duration::from_secs(5)),
            Ok(Tell::Done(Err(_)))
        ),
        "the link that started it is told it ended"
    );
    open_first.send(()).expect("the first is waiting");
    until(&jobs, &one, "done");
    std::thread::sleep(Duration::from_millis(100));
    assert!(!ran.load(Ordering::SeqCst), "a cancelled job does not run");
    assert_eq!(state(&jobs, &two), "cancelled");
    assert_eq!(jobs.cancel(&two).expect_err("ended").0, REFUSED);
    assert_eq!(jobs.cancel("job-99").expect_err("unknown").0, NOT_FOUND);
}

#[test]
fn a_running_job_is_asked_to_stop_and_ends_cancelled_and_the_next_one_runs() {
    let jobs = Arc::new(Jobs::default());
    let hung: Run = Box::new(|_, cancel| {
        let by = Instant::now() + Duration::from_secs(10);
        while !cancel.load(Ordering::SeqCst) && Instant::now() < by {
            std::thread::sleep(Duration::from_millis(5));
        }
        Err((REFUSED, "cancelled".to_owned()))
    });
    let told = Arc::new(AtomicUsize::new(0));
    {
        let told = Arc::clone(&told);
        jobs.tell_failures(move || {
            Arc::new(move || {
                told.fetch_add(1, Ordering::SeqCst);
            })
        });
    }
    let started = Arc::new(Mutex::new(Vec::new()));
    let (next, open_next) = gated("next", &started);
    let one = id(&jobs.submit(spec("one"), hung, None));
    let two = id(&jobs.submit(spec("two"), next, None));
    until(&jobs, &one, "running");
    let row = wire(&jobs.cancel(&one).expect("a running job is asked to stop"));
    assert_eq!(
        row["state"], "running",
        "it ends when its install does: {row}"
    );
    until(&jobs, &one, "cancelled");
    until(&jobs, &two, "running");
    open_next.send(()).expect("the next is waiting");
    until(&jobs, &two, "done");
    assert_eq!(told.load(Ordering::SeqCst), 0, "a cancel is not a failure");
}

#[test]
fn a_job_that_fails_says_why_and_tells_the_person() {
    let jobs = Arc::new(Jobs::default());
    let (tell, told) = std::sync::mpsc::channel();
    jobs.tell_failures(move || {
        let tell = tell.clone();
        Arc::new(move || tell.send(()).expect("the test listens"))
    });
    let failing: Run =
        Box::new(|_, _| Err::<Applied, (i32, String)>((REFUSED, "no disk".to_owned())));
    let one = id(&jobs.submit(spec("one"), failing, None));
    until(&jobs, &one, "failed");
    let row = wire(&jobs.rows().remove(0));
    assert_eq!(row["error"]["message"], "no disk", "{row}");
    // The row says failed before the person is told.
    told.recv_timeout(std::time::Duration::from_secs(300))
        .expect("the person is told");
    assert!(told.try_recv().is_err(), "told once");
}

fn form(secret: bool) -> coqui_acp_api::LoginForm {
    let mut properties = json!({"user": {"type": "string"}});
    if secret {
        properties["token"] = json!({"type": "string", "writeOnly": true});
    }
    let schema = guatiao_serde::adapt::to_value_in(
        &json!({"type": "object", "properties": properties}),
        coqui_acp_api::guatiao::Alloc::rust(),
    )
    .expect("a schema");
    coqui_acp_api::LoginForm::new("Login", schema)
}

/// A job that asks one question, records the user it was answered and says how it ended.
fn asking(seen: &Arc<Mutex<Vec<String>>>, secret: bool) -> Run {
    let seen = Arc::clone(seen);
    Box::new(move |sink: Arc<dyn Sink>, _| {
        let answer = sink.ask(form(secret)).map_err(|why| (REFUSED, why))?;
        let user = serde_json::to_value(guatiao_serde::Serializable::from(&answer.values))
            .map_or(String::new(), |values| {
                values["user"].as_str().unwrap_or("").to_owned()
            });
        seen.lock().expect("not poisoned").push(user);
        Ok(applied(Some("2.0.0")))
    })
}

/// Jobs whose questions are sealed to a key, as a host with a secret to bind with does.
fn sealing_jobs() -> Arc<Jobs> {
    let jobs = Arc::new(Jobs::default());
    jobs.seal_with(|| {
        Arc::new(|_| {
            let key = coqui_acp::secret::LinkKey::derive(&[7_u8; 32]).expect("a key");
            crate::secrets::ask::Asker::new(&key)
        })
    });
    jobs
}

#[test]
fn a_job_that_asks_waits_with_its_question_and_an_answer_resumes_it_with_no_link_held() {
    let jobs = Arc::new(Jobs::default());
    let seen = Arc::new(Mutex::new(Vec::new()));
    // Started by `store/queue`: no link follows it.
    let one = id(&jobs.submit(spec("one"), asking(&seen, false), None));
    until(&jobs, &one, "waiting");
    let row = wire(&jobs.rows().remove(0));
    assert_eq!(row["question"]["title"], "Login", "{row}");
    assert!(
        row["question"]["schema"]["properties"]["user"].is_object(),
        "{row}"
    );
    assert!(
        row["question"]["sealing"].is_null(),
        "a question with no secret and no key to seal with is not sealed: {row}"
    );
    assert_eq!(
        jobs.answer(&one, &json!({"values": 5})).expect_err("bad").0,
        BAD_PARAMS
    );
    let row = wire(
        &jobs
            .answer(&one, &json!({"values": {"user": "ada"}}))
            .expect("answered"),
    );
    assert_eq!(row["state"], "running", "{row}");
    assert!(
        row["question"].is_null(),
        "the question goes once it is answered: {row}"
    );
    until(&jobs, &one, "done");
    assert_eq!(*seen.lock().expect("not poisoned"), ["ada"]);
    assert_eq!(
        jobs.answer(&one, &json!({})).expect_err("asks nothing").0,
        REFUSED
    );
    assert_eq!(
        jobs.answer("job-9", &json!({})).expect_err("unknown").0,
        NOT_FOUND
    );
}

#[test]
fn a_secret_is_never_taken_as_text_and_a_host_that_cannot_seal_does_not_ask_for_one() {
    let jobs = Arc::new(Jobs::default());
    let seen = Arc::new(Mutex::new(Vec::new()));
    let one = id(&jobs.submit(spec("one"), asking(&seen, true), None));
    until(&jobs, &one, "failed");
    let row = wire(&jobs.rows().remove(0));
    assert!(
        row["error"]["message"]
            .as_str()
            .is_some_and(|why| why.contains("cannot ask")),
        "{row}"
    );

    let jobs = sealing_jobs();
    let two = id(&jobs.submit(spec("two"), asking(&seen, true), None));
    until(&jobs, &two, "waiting");
    let refused = jobs
        .answer(
            &two,
            &json!({"values": {"user": "ada"}, "secrets": {"token": "plain-CANARY"}}),
        )
        .expect_err("a secret as text");
    assert_eq!(refused.0, BAD_PARAMS);
    assert!(!refused.1.contains("plain-CANARY"));
    assert_eq!(
        jobs.answer(&two, &json!({"values": {"user": "ada"}}))
            .expect_err("unsealed values")
            .0,
        BAD_PARAMS,
        "a sealed question takes its answer sealed"
    );
    assert_eq!(
        wire(&jobs.rows().remove(0))["state"],
        "waiting",
        "refusals leave it waiting"
    );
    assert!(seen.lock().expect("not poisoned").is_empty());
}

#[test]
fn a_sealed_question_has_a_key_in_its_row_that_is_never_the_private_half_and_a_bad_answer_makes_a_new_one()
 {
    let jobs = sealing_jobs();
    let seen = Arc::new(Mutex::new(Vec::new()));
    let one = id(&jobs.submit(spec("one"), asking(&seen, true), None));
    until(&jobs, &one, "waiting");
    let row = wire(&jobs.rows().remove(0));
    let sealing = row["question"]["sealing"].clone();
    let key = sealing["recipient"].clone();
    assert!(
        key.is_object(),
        "the question carries the public key it is sealed to: {row}"
    );
    assert_eq!(sealing["sessionId"], "store:one_store");
    let text = row.to_string().to_lowercase();
    for word in ["private", "secretkey", "seed", "decrypt"] {
        assert!(!text.contains(word), "{word} is in the row: {row}");
    }
    let refused = jobs
        .answer(
            &one,
            &json!({"sealed": {"action": "accept", "plain": {}, "sealed": "nope", "auth": "nope"}}),
        )
        .expect_err("not an answer to this key");
    assert_eq!(refused.0, REFUSED);
    let again = wire(&jobs.rows().remove(0));
    assert_eq!(again["state"], "waiting", "{again}");
    assert_ne!(
        again["question"]["sealing"]["recipient"], key,
        "the key the try used is gone: {again}"
    );
    // A cancel ends the key with the question.
    jobs.cancel(&one).expect("cancelled");
    until(&jobs, &one, "cancelled");
    assert!(wire(&jobs.rows().remove(0))["question"].is_null());
}

#[test]
fn a_cancel_while_a_job_waits_at_its_question_ends_it_cancelled() {
    let jobs = Arc::new(Jobs::default());
    let seen = Arc::new(Mutex::new(Vec::new()));
    let one = id(&jobs.submit(spec("one"), asking(&seen, false), None));
    until(&jobs, &one, "waiting");
    jobs.cancel(&one).expect("cancelled");
    until(&jobs, &one, "cancelled");
    assert!(seen.lock().expect("not poisoned").is_empty());
}

#[test]
fn a_job_outlives_the_link_that_started_it_and_a_new_link_sees_it() {
    let jobs = Arc::new(Jobs::default());
    let (open, gate) = mpsc::channel::<()>();
    let (link, hears) = mpsc::channel();
    let said: Run = Box::new(move |sink: Arc<dyn Sink>, _| {
        sink.event(Event::Say("working".to_owned()));
        let _ = gate.recv();
        Ok(applied(Some("2.0.0")))
    });
    let one = id(&jobs.submit(spec("one"), said, Some(link)));
    until(&jobs, &one, "running");
    assert!(matches!(
        hears.recv_timeout(Duration::from_secs(5)),
        Ok(Tell::Row(_) | Tell::Event(Event::Say(_)))
    ));
    // The dialog's link goes away.
    drop(hears);
    open.send(()).expect("the job is waiting");
    until(&jobs, &one, "done");
    let row = wire(&jobs.rows().remove(0));
    assert_eq!(row["lines"], json!(["working"]), "{row}");
    assert_eq!(row["result"]["applied"], true);
}

#[test]
fn a_watching_link_hears_each_change_of_each_job_once_per_look() {
    let jobs = Arc::new(Jobs::default());
    let watch = Watch::default();
    assert!(
        watch.pending().is_empty(),
        "a link that did not ask hears nothing"
    );
    watch.start(&jobs);
    let (open, gate) = mpsc::channel::<()>();
    let (said, heard) = mpsc::channel::<()>();
    let moving: Run = Box::new(move |sink: Arc<dyn Sink>, _| {
        sink.event(Event::Progress(canoa::store::Progress::new(
            "Downloading",
            1,
            Some(4),
        )));
        let _ = said.send(());
        let _ = gate.recv();
        Ok(applied(Some("2.0.0")))
    });
    let one = id(&jobs.submit(spec("one"), moving, None));
    heard
        .recv_timeout(Duration::from_secs(5))
        .expect("it moved");
    let notices = watch.pending();
    assert_eq!(
        notices.len(),
        1,
        "queued, running and the progress are one row: the latest"
    );
    let notice: Value = serde_json::from_slice(&notices[0]).expect("json");
    assert_eq!(notice["method"], "store/job");
    assert_eq!(notice["params"]["job"]["id"], one);
    assert_eq!(notice["params"]["job"]["state"], "running");
    assert_eq!(notice["params"]["job"]["progress"]["fraction"], 0.25);
    open.send(()).expect("it waits");
    until(&jobs, &one, "done");
    let notices = watch.pending();
    let notice: Value = serde_json::from_slice(&notices[0]).expect("json");
    assert_eq!(notice["params"]["job"]["state"], "done");
}

#[test]
fn the_list_keeps_the_newest_ended_jobs_only() {
    let jobs = Arc::new(Jobs::default());
    let mut last = String::new();
    for index in 0..60 {
        let quick: Run = Box::new(|_, _| Ok(applied(None)));
        last = id(&jobs.submit(spec(&format!("p{index}")), quick, None));
        until(&jobs, &last, "done");
    }
    let rows: Vec<Value> = jobs.rows().iter().map(wire).collect();
    assert_eq!(rows.len(), KEPT_ENDED, "{}", rows.len());
    assert_eq!(rows.last().expect("a job")["id"], last);
}
