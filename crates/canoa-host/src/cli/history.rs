//! `canoa history`: the control channel's `history/stores`, `history/sessions`, `history/copy`, `history/delete` and `history/sql`,
//! run on a home no host holds, through the same code the host answers them with.

use std::collections::BTreeMap;
use std::sync::Arc;

use serde_json::{Value, json};

use super::args::{ConfigArgs, HistoryCommand};
use super::{Failed, Front, commands, home_of};

/// The control request a command is, and the configuration it reads.
fn request_of(command: HistoryCommand) -> Result<(ConfigArgs, &'static str, Value), Failed> {
    let mut params = serde_json::Map::new();
    let mut put = |key: &str, value: Value| {
        params.insert(key.to_owned(), value);
    };
    let (config, method) = match command {
        HistoryCommand::Stores { config } => (config, "history/stores"),
        HistoryCommand::Sessions {
            store,
            harness,
            text,
            limit,
            after,
            config,
        } => {
            for (key, value) in [
                ("store", store),
                ("harness", harness),
                ("text", text),
                ("after", after),
            ] {
                if let Some(value) = value {
                    put(key, json!(value));
                }
            }
            if let Some(limit) = limit {
                put("limit", json!(limit));
            }
            (config, "history/sessions")
        }
        HistoryCommand::Copy {
            from,
            to,
            sessions,
            on_conflict,
            attachments,
            dry_run,
            config,
        } => {
            put("from", json!(from));
            put("to", json!(to));
            if !sessions.is_empty() {
                put("sessions", json!(sessions));
            }
            for (key, value) in [("on_conflict", on_conflict), ("attachments", attachments)] {
                if let Some(value) = value {
                    put(key, json!(value));
                }
            }
            put("dry_run", json!(dry_run));
            (config, "history/copy")
        }
        HistoryCommand::Delete { sessions, config } => {
            put("sessions", json!(sessions));
            (config, "history/delete")
        }
        HistoryCommand::Sql {
            text,
            store,
            params: given,
            max_rows,
            config,
        } => {
            put("text", json!(text));
            if let Some(store) = store {
                put("store", json!(store));
            }
            // A parameter is a number when it reads as one, `true` or `false`, `null`, else text.
            let values: Vec<Value> = given
                .iter()
                .map(|each| {
                    serde_json::from_str::<Value>(each)
                        .ok()
                        .filter(|value| !value.is_object() && !value.is_array())
                        .unwrap_or_else(|| json!(each))
                })
                .collect();
            put("params", json!(values));
            if let Some(max_rows) = max_rows {
                put("max_rows", json!(max_rows));
            }
            (config, "history/sql")
        }
    };
    Ok((config, method, Value::Object(params)))
}

/// `canoa history ...`.
pub(super) fn history(command: HistoryCommand, front: &dyn Front) -> Result<(), Failed> {
    let (args, method, params) = request_of(command)?;
    let config = commands::load_or_default(&args, front)?;
    let home = home_of(front)?;
    // The sessions are the host's to change while it runs; a command line that changed them under it would be racing it.
    let _held = home.lock("canoa history").map_err(|error| {
        Failed::run(format!(
            "{error}: a running host's sessions are read and changed through its control channel (the app's Settings > History)"
        ))
    })?;
    let registries = crate::control::providers::registries_of(Some(&config));
    let store = Arc::new(crate::history::Store::open_in(
        Some(home.dir().to_owned()),
        config.history.clone(),
        &registries,
    ));
    let control = crate::control::Control::open(
        None,
        crate::control::DEFAULT_MAX_RECORDS,
        crate::control::DEFAULT_MAX_RECORD_BYTES,
        Vec::new(),
    )
    .map_err(Failed::run)?
    .with_history(crate::control::Moves {
        store,
        targets: BTreeMap::new(),
        homes: crate::control::Homes::default(),
    });
    let request = json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params});
    let answer = control
        .handle(
            &crate::control::Caller::Owner,
            request.to_string().as_bytes(),
        )
        .ok_or_else(|| Failed::run("the control channel gave no answer"))?;
    let answer: Value = serde_json::from_slice(&answer).map_err(Failed::run)?;
    if let Some(error) = answer.get("error") {
        let why = error
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or("the request was refused");
        return Err(Failed::run(why));
    }
    commands::print(front, &answer["result"].to_string())
}
