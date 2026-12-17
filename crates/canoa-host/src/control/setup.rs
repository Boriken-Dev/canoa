//! `setup/state`, `setup/submit` and `setup/skip`: what must be in place before something starts, and the answers to it.
//!
//! A key that holds `services.setup` (the owner always does) reads the state whole and answers it; any other key learns that a need
//! exists and what it is called, nothing it asks for. A secret in `values` is stored and never echoed: the answer holds the state,
//! which names no value.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "JSON answers are std's"
)]

use serde_json::{Value, json};

use super::params::text;
use super::{BAD_PARAMS, Caller, Control, Grant, NOT_FOUND, REFUSED};
use crate::setup::{Answered, Failure};

type Outcome = Result<Value, (i32, String)>;

fn answered(answer: &Answered) -> Value {
    let mut out = json!({
        "result": answer.result,
        "state": serde_json::to_value(&answer.state).unwrap_or(Value::Null),
    });
    if let (Some(account), Some(object)) = (&answer.account, out.as_object_mut()) {
        object.insert("account".to_owned(), json!(account));
    }
    if let (Some(route), Some(object)) = (&answer.route, out.as_object_mut()) {
        object.insert("route".to_owned(), Value::String(route.clone()));
    }
    out
}

fn refused(failure: Failure) -> (i32, String) {
    match failure {
        Failure::NoNeed(why) => (NOT_FOUND, why),
        Failure::Values(why) => (BAD_PARAMS, why),
        Failure::Refused(why) => (REFUSED, why),
    }
}

impl Control {
    pub(super) fn r_setup(&self, caller: &Caller, method: &str, params: &Value) -> Outcome {
        let Some(setup) = &self.setup else {
            return if method == "setup/state" {
                Ok(json!({"phase": "ready", "needs": [], "blocked": [], "revision": ""}))
            } else {
                Err((REFUSED, "this host has nothing to set up".to_owned()))
            };
        };
        match method {
            "setup/state" => {
                let state = setup.state();
                if caller.may(Grant::ServicesSetup) {
                    Ok(serde_json::to_value(&state).unwrap_or(Value::Null))
                } else {
                    Ok(state.redacted())
                }
            }
            "setup/submit" => {
                let need = text(params, "need")?;
                let values = params.get("values").unwrap_or(&Value::Null);
                setup
                    .submit(need, values)
                    .map(|answer| answered(&answer))
                    .map_err(refused)
            }
            _ => {
                let need = text(params, "need")?;
                setup
                    .skip(need)
                    .map(|answer| answered(&answer))
                    .map_err(refused)
            }
        }
    }
}
