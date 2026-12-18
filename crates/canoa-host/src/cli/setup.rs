//! `canoa setup`: what must be in place before something starts, as the first-start screen and the Setup needed page show it.
//!
//! It works on the home (canoa.cfg, the secret store, the accounts), whether or not a host runs on it: a running host reads its
//! state anew within a few seconds and starts what was waiting. A secret is typed without echo at a terminal, or read as one line
//! of standard input, and never taken from an argument.

use std::path::Path;
use std::sync::Arc;

use serde_json::{Map, Value};
use zeroize::Zeroizing;

use super::args::{ConfigArgs, Format, SetupArgs};
use super::{Failed, Front, commands, home_of};
use crate::config::Config;
use crate::setup::{Failure, NeedState, Phase, Row, Setup, State};

/// The setup of the home `args` names.
fn setup_of(args: &ConfigArgs, front: &dyn Front) -> Result<Arc<Setup>, Failed> {
    let layers = commands::layers_of(args, front, false)?;
    let home = home_of(front)?;
    let dir = layers
        .own
        .parent()
        .map_or_else(|| Path::new("").to_path_buf(), Path::to_path_buf);
    let config = match Config::load_layers(&layers) {
        Err(crate::ConfigError::Read { source, .. })
            if source.kind() == std::io::ErrorKind::NotFound =>
        {
            Config::from_str_in("", &dir).map_err(Failed::usage)?
        }
        loaded => loaded.map_err(Failed::usage)?,
    };
    // What the loaded libraries state is read from the configuration just read, a home with no file included.
    crate::contributions::ensure(&config);
    let services = Arc::new(crate::services::HostServices::new(
        &config,
        Some(layers),
        Some(home.dir().to_path_buf()),
    ));
    let catalog = crate::secrets::catalog::Catalog::of(&config, Some(home.dir()));
    let vault =
        crate::secrets::vault::Vault::standalone(catalog, config.secrets.clone(), home.dir());
    let accounts = if config.accounts.is_empty() {
        None
    } else {
        crate::accounts::Accounts::open(&config, home.dir()).ok()
    };
    Ok(Setup::new(crate::setup::HostGround::new(
        services,
        Some(vault),
        accounts,
    )))
}

fn line_of(row: &Row) -> String {
    let state = match row.state {
        NeedState::Unmet => {
            if row.required {
                "needed"
            } else {
                "unmet"
            }
        }
        NeedState::Skipped => "left",
        NeedState::Met => "ok",
    };
    let blocks = if row.blocks.is_empty() || row.state == NeedState::Met {
        String::new()
    } else {
        format!(" (keeps {} stopped)", row.blocks.join(", "))
    };
    format!("{state:<7} {}  {}{blocks}", row.id, row.title)
}

fn show(front: &dyn Front, state: &State, format: Format) -> Result<(), Failed> {
    match format {
        Format::Json => commands::print(front, &serde_json::to_string(state).map_err(Failed::run)?),
        Format::Text => {
            commands::print(front, &format!("setup: {}", state.phase.word()))?;
            for row in &state.needs {
                commands::print(front, &line_of(row))?;
            }
            for blocked in &state.blocked {
                commands::print(front, &format!("stopped {}: {}", blocked.what, blocked.why))?;
            }
            Ok(())
        }
    }
}

/// The exit a list ends with: 1 while a need something cannot run without waits.
fn listed(state: &State) -> Result<(), Failed> {
    if state.required_unmet() {
        let waiting: Vec<&str> = state
            .unmet()
            .filter(|row| row.required)
            .map(|row| row.id.as_str())
            .collect();
        return Err(Failed::run(format!(
            "setup is needed: {}",
            waiting.join(", ")
        )));
    }
    Ok(())
}

fn failed(failure: Failure) -> Failed {
    match failure {
        Failure::NoNeed(why) | Failure::Values(why) => Failed::usage(why),
        Failure::Refused(why) => Failed::run(why),
    }
}

/// The values an answer is made of: each `--input KEY=VALUE`, and `value` asked for when the need takes one and none was given.
fn values_of(row: &Row, args: &SetupArgs, front: &dyn Front) -> Result<Map<String, Value>, Failed> {
    let mut values = commands_inputs(&args.inputs)?;
    if let Some(path) = &args.file {
        let bytes = Zeroizing::new(std::fs::read(path).map_err(|error| {
            Failed::usage(format!("{} cannot be read: {error}", path.display()))
        })?);
        values.insert(
            "file".to_owned(),
            Value::String(data_encoding::BASE64.encode(&bytes)),
        );
        return Ok(values);
    }
    let one_value = matches!(row.kind, "secret" | "unlock") || row.schema.is_none();
    if row.kind == "sign_in" || !one_value || values.contains_key("value") {
        return Ok(values);
    }
    let secret = matches!(row.kind, "secret" | "unlock");
    let prompt = format!("{}: ", row.title);
    match front.ask(&prompt, secret).map_err(Failed::run)? {
        Some(answer) => {
            let answer = Zeroizing::new(answer);
            if secret || !answer.is_empty() {
                values.insert("value".to_owned(), Value::String((*answer).clone()));
            }
            Ok(values)
        }
        None => Err(Failed::usage(
            "this front cannot ask: give the value with --input value=...",
        )),
    }
}

fn commands_inputs(pairs: &[String]) -> Result<Map<String, Value>, Failed> {
    let mut map = Map::new();
    for pair in pairs {
        let Some((key, value)) = pair.split_once('=') else {
            return Err(Failed::usage("--input is KEY=VALUE"));
        };
        // A value reads as JSON when it is (`true`, `3`, a table), else as text.
        map.insert(
            key.to_owned(),
            serde_json::from_str(value).unwrap_or_else(|_| Value::String(value.to_owned())),
        );
    }
    Ok(map)
}

/// `canoa setup [NEED] [--input KEY=VALUE] [--skip NEED]`.
pub(super) fn run(args: SetupArgs, front: &dyn Front) -> Result<(), Failed> {
    let setup = setup_of(&args.config, front)?;
    if let Some(skip) = &args.skip {
        let answer = setup.skip(skip).map_err(failed)?;
        return show(front, &answer.state, args.config.format);
    }
    let Some(need) = &args.need else {
        let state = setup.state();
        show(front, &state, args.config.format)?;
        return listed(&state);
    };
    let row = setup
        .state()
        .needs
        .into_iter()
        .find(|row| &row.id == need)
        .ok_or_else(|| Failed::usage(format!("there is no need {need}")))?;
    let values = values_of(&row, &args, front)?;
    let answer = setup.submit(need, &Value::Object(values)).map_err(failed)?;
    match args.config.format {
        Format::Json => {
            let mut out = serde_json::json!({
                "result": answer.result,
                "phase": answer.state.phase,
            });
            if let (Some(account), Some(object)) = (&answer.account, out.as_object_mut()) {
                object.insert("account".to_owned(), Value::String(account.clone()));
            }
            commands::print(front, &out.to_string())
        }
        Format::Text => {
            match (&answer.account, answer.result) {
                (Some(account), _) => commands::print(
                    front,
                    &format!("sign in with: canoa accounts login {account}"),
                )?,
                (None, result) => commands::print(front, &format!("{result}: {}", row.title))?,
            }
            if answer.state.phase != Phase::Ready {
                commands::print(
                    front,
                    &format!("still to do: {}", answer.state.unmet().count()),
                )?;
            }
            Ok(())
        }
    }
}
