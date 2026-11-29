//! `secrets/*`: the person's own list of the secrets this host holds. The table shows where each is kept, what it is called and how
//! long it has left, never what it is; the value is read only when the person asks for it (`secrets/reveal`), and a secret is typed
//! only into a form sealed to the key that asked (`secrets/set`), so a typed value never crosses the link in the clear.
//!
//! No method lists values, and none is the agent's: an agent asks for a secret by name through its own tools and is answered with a
//! handle.

use alloc::sync::Arc;

use canoa::connection_layer::{Person, Refusal, Unlocking, Vault, VaultError};
use serde_json::{Map, Value, json};

/// A refusal and the words that tell the person why.
type Failed = (Refusal, String);
type Outcome = Result<Value, Failed>;

/// The methods that put a form to the person.
pub(crate) const ASKING: [&str; 2] = ["set", "unlock"];

fn bad(why: &str) -> Failed {
    (Refusal::BadParams, why.to_owned())
}

/// A text parameter: `None` when it is absent or null.
fn text_param<'a>(params: &'a Value, name: &str) -> Result<Option<&'a str>, Failed> {
    match params.get(name) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(text)) => Ok(Some(text)),
        Some(_) => Err(bad(&format!("{name} is text"))),
    }
}

/// The provider entry and the secret's name a request names.
fn target(params: &Value) -> Result<(&str, &str), Failed> {
    let provider = text_param(params, "provider")?
        .filter(|text| !text.is_empty())
        .ok_or_else(|| bad("provider is text"))?;
    let name = text_param(params, "name")?
        .filter(|text| !text.is_empty())
        .ok_or_else(|| bad("name is text"))?;
    if let Some(why) = canoa::secret_provider::name_problem(name) {
        return Err((Refusal::BadParams, why));
    }
    Ok((provider, name))
}

/// `secrets/configure` `{"name", "provider", "settings"?, "from"?, "unlock_with"?, "keep"?}` sets up the entry `name` of
/// `[secrets.providers]`, or `{"name", "remove": true}` takes it away. A setting is plain data; one the provider's schema marks secret
/// is never written, and is given instead as `from`: `{setting: {"entry", "name"}}`, the secret another entry gives (the form, for one
/// the person types). `unlock_with` (`"entry:name"`) names the secret another entry gives that unlocks a provider that can be locked.
fn configure(vault: &dyn Vault, params: &Value) -> Outcome {
    let name = text_param(params, "name")?
        .filter(|text| !text.is_empty())
        .ok_or_else(|| bad("name is text"))?;
    let remove = params.get("remove") == Some(&Value::Bool(true));
    let table = if remove {
        None
    } else {
        let provider = text_param(params, "provider")?
            .filter(|text| !text.is_empty())
            .ok_or_else(|| bad("provider is text"))?;
        let mut table = Map::new();
        table.insert("provider".to_owned(), json!(provider));
        if let Some(keep) = text_param(params, "keep")? {
            table.insert("keep".to_owned(), json!(keep));
        }
        match params.get("settings") {
            None | Some(Value::Null) => {}
            Some(Value::Object(settings)) => {
                for (key, value) in settings {
                    table.insert(key.clone(), value.clone());
                }
            }
            Some(_) => return Err(bad("settings is an object")),
        }
        match params.get("from") {
            None | Some(Value::Null) => {}
            Some(from @ Value::Object(_)) => {
                table.insert("from".to_owned(), from.clone());
            }
            Some(_) => return Err(bad("from is an object")),
        }
        if let Some(unlock_with) = text_param(params, "unlock_with")? {
            table.insert("unlock_with".to_owned(), json!(unlock_with));
        }
        Some(table)
    };
    vault
        .configure(name, table)
        .map_err(|why| (Refusal::Refused, why))?;
    Ok(json!({"name": name, "saved": !remove, "removed": remove}))
}

fn vault_failed(error: &VaultError) -> Failed {
    match error {
        VaultError::NotFound(why) => (Refusal::NotFound, why.clone()),
        VaultError::Refused(why) => (Refusal::Refused, why.clone()),
    }
}

/// `secrets/providers`, `secrets/list`, `secrets/reveal`, `secrets/forget` and `secrets/configure`.
pub(crate) fn call(vault: &dyn Vault, method: &str, params: &Value) -> Outcome {
    match method {
        "configure" => configure(vault, params),
        "providers" => Ok(vault.providers()),
        "list" => Ok(vault.list()),
        "reveal" => {
            let (provider, name) = target(params)?;
            // The value is read for the person who asked, and goes nowhere else.
            match vault.reveal(provider, name) {
                Ok(Some(value)) => Ok(json!({"value": value.as_str()})),
                Ok(None) => Err((
                    Refusal::NotFound,
                    format!("{provider} holds no secret called {name}"),
                )),
                Err(why) => Err((Refusal::Refused, why)),
            }
        }
        "forget" => {
            let (provider, name) = target(params)?;
            vault
                .forget(provider, name)
                .map(|forgot| json!({"forgot": forgot}))
                .map_err(|why| (Refusal::Refused, why))
        }
        _ => Err((Refusal::NoMethod, "this host has no such method".to_owned())),
    }
}

/// Puts `schema` to the person and waits for the answer.
fn ask(
    person: &dyn Person,
    title: &str,
    schema: &str,
) -> Result<canoa::connection_layer::Answer, Failed> {
    person
        .ask(title, schema, person.wait())
        .map_err(|why| (Refusal::Refused, why))
}

/// `secrets/set` `{"provider", "name"}`: the person is asked for the value, sealed to the key that asked, and it is kept in the
/// provider entry's own store or in memory as the person chose. A form declined, a link that ends, or no answer in time sets nothing.
fn set(vault: &dyn Vault, person: Option<&dyn Person>, params: &Value) -> Outcome {
    let person = person.ok_or_else(|| {
        (
            Refusal::Refused,
            "this host has no secret to seal a typed answer with, so it cannot ask".to_owned(),
        )
    })?;
    let (provider, name) = target(params)?;
    let schema = vault.set_form(provider).map_err(|why| vault_failed(&why))?;
    let title = format!("Set the secret {name} in {provider}");
    let answer = ask(person, &title, &schema)?;
    let Some(value) = answer.secrets.get("value") else {
        return Err(bad("the form came back with no value"));
    };
    let keep = answer
        .plain
        .get("keep")
        .and_then(Value::as_str)
        .unwrap_or("session");
    vault
        .set(provider, name, value.as_bytes(), keep)
        .map(|()| json!({"set": true}))
        .map_err(|why| (Refusal::Refused, why))
}

/// `secrets/unlock` `{"provider"}`: unlocks the provider entry with what the host holds (the secret another entry gives, or what the
/// person typed before), and when it holds none asks the person for the password through a form sealed to the key that asked, which
/// it keeps as the person chose. A provider that takes no password from the host opens a prompt of its own, which the person answers
/// there. A wrong password is refused with the provider's words and kept nowhere.
fn unlock(vault: &dyn Vault, person: Option<&dyn Person>, params: &Value) -> Outcome {
    let provider = match text_param(params, "provider")? {
        Some(provider) if !provider.is_empty() => provider,
        _ => return Err(bad("provider is text")),
    };
    let form = match vault.unlock(provider).map_err(|why| vault_failed(&why))? {
        Unlocking::Done => return Ok(json!({"unlocked": true})),
        Unlocking::Password(form) => form,
    };
    let person = person.ok_or_else(|| {
        (
            Refusal::Refused,
            "this host has no secret to seal a typed answer with, so it cannot ask".to_owned(),
        )
    })?;
    let title = format!("Unlock {provider}");
    let answer = ask(person, &title, &form)?;
    let Some(secret) = answer.secrets.get("secret") else {
        return Err(bad("the form came back with no password"));
    };
    let keep = answer
        .plain
        .get("keep")
        .and_then(Value::as_str)
        .unwrap_or("session");
    vault
        .unlock_typed(provider, secret, keep)
        .map(|()| json!({"unlocked": true}))
        .map_err(|why| (Refusal::Refused, why))
}

/// A method of the `secrets` namespace, whatever it needs.
pub(crate) fn run(
    vault: &Arc<dyn Vault>,
    person: Option<&dyn Person>,
    method: &str,
    params: &Value,
) -> Outcome {
    match method {
        "set" => set(&**vault, person, params),
        "unlock" => unlock(&**vault, person, params),
        _ => call(&**vault, method, params),
    }
}
