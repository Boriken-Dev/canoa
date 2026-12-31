//! `secrets/*`: the person's own list of the secrets this host holds. The table shows where each is kept, what it is called and how
//! long it has left, never what it is; the value is read only when the person asks for it (`secrets/reveal`), and a secret is typed
//! only into a form sealed to the key that asked (`secrets/set`), so a typed value never crosses the link in the clear.
//!
//! No method lists values, and none is the agent's: an agent asks for a secret by name through its own tools and is answered with a
//! handle.

use alloc::sync::Arc;
use core::time::Duration;

use canoa::connection_layer::{
    ControlCall, ControlReply, KEEP_FIELD, NearbyVault, PASSWORD_AGAIN_FIELD, PASSWORD_FIELD,
    Person, Refusal, Unlocking, VALUE_FIELD, Vault, VaultError,
};
use coqui_acp_api::guatiao::{FromValue, ToValue};
use guatiao_serde::Serde;
use serde_json::{Map, Value};

use crate::texts;

/// The methods that put a form to the person.
pub(crate) const ASKING: [&str; 2] = ["set", "unlock"];

/// How long a typed value is kept when the form does not say.
const DEFAULT_KEEP: &str = "session";

fn bad(why: &str) -> ControlReply {
    ControlReply::refused(Refusal::BadParams, why)
}

fn refused(why: impl Into<String>) -> ControlReply {
    ControlReply::refused(Refusal::Refused, why)
}

/// A text parameter that is not empty.
fn required(value: Option<String>, name: &str) -> Result<String, ControlReply> {
    value
        .filter(|text| !text.is_empty())
        .ok_or_else(|| bad(&format!("{name} is text")))
}

/// What `secrets/reveal`, `secrets/forget` and `secrets/set` take: the provider entry and the secret's name in it.
#[derive(FromValue, Debug)]
#[map(crate = ::coqui_acp_api::guatiao)]
struct TargetParams {
    provider: Option<String>,
    name: Option<String>,
    /// The person's language, in which a form is put to them.
    language: Option<String>,
}

/// What `secrets/unlock` takes.
#[derive(FromValue, Debug)]
#[map(crate = ::coqui_acp_api::guatiao)]
struct UnlockParams {
    provider: Option<String>,
    language: Option<String>,
}

/// What `secrets/configure` takes: the entry `name` of `[secrets.providers]`, and either what to set it up with, `remove`, or
/// `enabled` alone, which switches it off or back on.
///
/// A setting is plain data. One the provider's schema marks secret is never written, and is given instead as `from`:
/// `{setting: {"entry", "name"}}`, the secret another entry gives. `unlock_with` (`"entry:name"`) names the secret another entry
/// gives that unlocks a provider that can be locked.
#[derive(FromValue, Debug)]
#[map(crate = ::coqui_acp_api::guatiao)]
struct ConfigureParams {
    name: Option<String>,
    remove: Option<bool>,
    provider: Option<String>,
    keep: Option<String>,
    settings: Option<Serde<Map<String, Value>>>,
    from: Option<Serde<Map<String, Value>>>,
    unlock_with: Option<String>,
    enabled: Option<bool>,
}

/// What `secrets/nearby` takes: how long to listen, which the host cuts.
#[derive(FromValue, Debug)]
#[map(crate = ::coqui_acp_api::guatiao)]
struct NearbyParams {
    seconds: Option<u64>,
}

/// What `secrets/look_nearby` takes.
#[derive(FromValue, Debug)]
#[map(crate = ::coqui_acp_api::guatiao)]
struct LookNearbyParams {
    always: Option<bool>,
}

/// What `secrets/nearby` answers: machines that say they share vaults, which nothing has proven.
#[derive(ToValue, Debug)]
#[map(crate = ::coqui_acp_api::guatiao)]
struct NearbyReply {
    nearby: Vec<NearbyVault>,
}

/// What `secrets/look_nearby` answers.
#[derive(ToValue, Debug)]
#[map(crate = ::coqui_acp_api::guatiao)]
struct LookNearbyReply {
    always: bool,
}

/// The entry of `[secrets.providers]` a configure writes: its provider and keep, the provider's settings beside them, and where
/// a secret setting is taken from.
#[derive(ToValue, Debug)]
#[map(crate = ::coqui_acp_api::guatiao)]
struct ProviderTable {
    provider: String,
    keep: Option<String>,
    #[map(flatten)]
    settings: Serde<Map<String, Value>>,
    from: Option<Serde<Map<String, Value>>>,
    unlock_with: Option<String>,
    enabled: Option<bool>,
}

/// The entry of `[secrets.providers]` a switch writes.
#[derive(ToValue, Debug)]
#[map(crate = ::coqui_acp_api::guatiao)]
struct SwitchTable {
    enabled: bool,
}

/// What `secrets/configure` answers.
#[derive(ToValue, Debug)]
#[map(crate = ::coqui_acp_api::guatiao)]
struct ConfigureReply {
    name: String,
    saved: bool,
    removed: bool,
}

/// What `secrets/reveal` answers: the value, for the person who asked.
#[derive(ToValue, Debug)]
#[map(crate = ::coqui_acp_api::guatiao)]
struct RevealReply {
    value: String,
}

/// What `secrets/forget` answers.
#[derive(ToValue, Debug)]
#[map(crate = ::coqui_acp_api::guatiao)]
struct ForgetReply {
    forgot: bool,
}

/// What `secrets/set` answers.
#[derive(ToValue, Debug)]
#[map(crate = ::coqui_acp_api::guatiao)]
struct SetReply {
    set: bool,
}

/// What `secrets/unlock` answers.
#[derive(ToValue, Debug)]
#[map(crate = ::coqui_acp_api::guatiao)]
struct UnlockReply {
    unlocked: bool,
}

/// How long the person chose to keep what they typed, from the plain values their answer holds.
fn keep_of(plain: &Map<String, Value>) -> String {
    plain
        .get(KEEP_FIELD)
        .and_then(Value::as_str)
        .unwrap_or(DEFAULT_KEEP)
        .to_owned()
}

/// The provider entry and the secret's name a request names, and the language it asks in.
fn target(call: &ControlCall) -> Result<(String, String, String), ControlReply> {
    let params: TargetParams = call.params()?;
    let provider = required(params.provider, "provider")?;
    let name = required(params.name, "name")?;
    if let Some(why) = canoa::secret_provider::name_problem(&name) {
        return Err(ControlReply::refused(Refusal::BadParams, why));
    }
    let language = texts::language_of(params.language.as_deref()).to_owned();
    Ok((provider, name, language))
}

/// The table of canoa.cfg `entry` says.
// typed-boundary: free-form a table of canoa.cfg, a provider's own settings beside the host's keys
fn written(entry: &impl ToValue) -> Result<Map<String, Value>, ControlReply> {
    let text = canoa::typed::to_json(entry).map_err(refused)?;
    serde_json::from_str(&text).map_err(|why| refused(why.to_string()))
}

/// `secrets/configure` sets up the entry `name` of `[secrets.providers]`, switches it, or takes it away with `remove`.
fn configure(vault: &dyn Vault, call: &ControlCall) -> Result<ControlReply, ControlReply> {
    let params: ConfigureParams = call.params()?;
    let name = required(params.name, "name")?;
    let remove = params.remove == Some(true);
    let table = if remove {
        None
    } else if let (Some(enabled), None) = (params.enabled, &params.provider) {
        Some(written(&SwitchTable { enabled })?)
    } else {
        Some(written(&ProviderTable {
            provider: required(params.provider, "provider")?,
            keep: params.keep,
            settings: params.settings.unwrap_or_default(),
            from: params.from,
            unlock_with: params.unlock_with,
            enabled: params.enabled,
        })?)
    };
    vault.configure(&name, table).map_err(refused)?;
    Ok(ControlReply::ok_with(&ConfigureReply {
        name,
        saved: !remove,
        removed: remove,
    }))
}

fn vault_failed(error: &VaultError) -> ControlReply {
    match error {
        VaultError::NotFound(why) => ControlReply::refused(Refusal::NotFound, why.clone()),
        VaultError::Refused(why) => refused(why.clone()),
    }
}

/// `secrets/providers`, `secrets/list`, `secrets/nearby`, `secrets/look_nearby`, `secrets/reveal`, `secrets/forget` and
/// `secrets/configure`.
pub(crate) fn call(vault: &dyn Vault, call: &ControlCall) -> Result<ControlReply, ControlReply> {
    match call.method.as_str() {
        "configure" => configure(vault, call),
        // The vault's own rows, which the host shapes for the person's page.
        "providers" => Ok(ControlReply::ok(vault.providers().to_string())),
        "list" => Ok(ControlReply::ok(vault.list().to_string())),
        "nearby" => {
            let params: NearbyParams = call.params()?;
            let found = vault.nearby(params.seconds.map(Duration::from_secs));
            let nearby = found.map_err(refused)?;
            Ok(ControlReply::ok_with(&NearbyReply { nearby }))
        }
        "look_nearby" => {
            let params: LookNearbyParams = call.params()?;
            let always = params
                .always
                .ok_or_else(|| bad("always is true or false"))?;
            vault.look_nearby(always).map_err(refused)?;
            Ok(ControlReply::ok_with(&LookNearbyReply { always }))
        }
        "reveal" => {
            let (provider, name, _) = target(call)?;
            // The value is read for the person who asked, and goes nowhere else.
            match vault.reveal(&provider, &name) {
                Ok(Some(value)) => Ok(ControlReply::ok_with(&RevealReply {
                    value: value.as_str().to_owned(),
                })),
                Ok(None) => Err(ControlReply::refused(
                    Refusal::NotFound,
                    format!("{provider} holds no secret called {name}"),
                )),
                Err(why) => Err(refused(why)),
            }
        }
        "forget" => {
            let (provider, name, _) = target(call)?;
            vault
                .forget(&provider, &name)
                .map(|forgot| ControlReply::ok_with(&ForgetReply { forgot }))
                .map_err(refused)
        }
        _ => Err(ControlReply::refused(
            Refusal::NoMethod,
            "this host has no such method",
        )),
    }
}

/// Puts `schema` to the person, said in `language` with `title`, and waits for the answer.
fn ask(
    person: &dyn Person,
    language: &str,
    title: &str,
    schema: &str,
) -> Result<canoa::connection_layer::Answer, ControlReply> {
    person
        .ask(
            &texts::say(language, title),
            &texts::say_schema(language, schema),
            person.wait(),
        )
        .map_err(refused)
}

fn no_one_to_ask() -> ControlReply {
    refused("this host has no secret to seal a typed answer with, so it cannot ask")
}

/// `secrets/set` `{"provider", "name"}`: the person is asked for the value, sealed to the key that asked, and it is kept in the
/// provider entry's own store or in memory as the person chose. A form declined, a link that ends, or no answer in time sets nothing.
fn set(
    vault: &dyn Vault,
    person: Option<&dyn Person>,
    call: &ControlCall,
) -> Result<ControlReply, ControlReply> {
    let person = person.ok_or_else(no_one_to_ask)?;
    let (provider, name, language) = target(call)?;
    let schema = vault
        .set_form(&provider)
        .map_err(|why| vault_failed(&why))?;
    let title = format!("Set the secret {name} in {provider}");
    let answer = ask(person, &language, &title, &schema)?;
    let Some(value) = answer.secrets.get(VALUE_FIELD) else {
        return Err(bad("the form came back with no value"));
    };
    let keep = keep_of(&answer.plain);
    vault
        .set(&provider, &name, value.as_bytes(), &keep)
        .map(|()| ControlReply::ok_with(&SetReply { set: true }))
        .map_err(refused)
}

/// `secrets/unlock` `{"provider"}`: unlocks the provider entry with what the host holds (the secret another entry gives, or what the
/// person typed before), and when it holds none asks the person for the password through a form sealed to the key that asked, which
/// it keeps as the person chose. A provider that takes no password from the host opens a prompt of its own, which the person answers
/// there. A wrong password is refused with the provider's words and kept nowhere.
fn unlock(
    vault: &dyn Vault,
    person: Option<&dyn Person>,
    call: &ControlCall,
) -> Result<ControlReply, ControlReply> {
    let params: UnlockParams = call.params()?;
    let language = texts::language_of(params.language.as_deref()).to_owned();
    let provider = required(params.provider, "provider")?;
    let unlocked = ControlReply::ok_with(&UnlockReply { unlocked: true });
    let (title, form, making) = match vault.unlock(&provider).map_err(|why| vault_failed(&why))? {
        Unlocking::Done => return Ok(unlocked),
        Unlocking::Password(form) => (format!("Unlock {provider}"), form, false),
        Unlocking::Making(form) => (format!("Make the vault {provider}"), form, true),
    };
    let person = person.ok_or_else(no_one_to_ask)?;
    let answer = ask(person, &language, &title, &form)?;
    let Some(secret) = answer.secrets.get(PASSWORD_FIELD) else {
        return Err(bad("the form came back with no password"));
    };
    if making && answer.secrets.get(PASSWORD_AGAIN_FIELD) != Some(secret) {
        return Err(bad(
            "the two passwords are not the same, so nothing was made",
        ));
    }
    let keep = keep_of(&answer.plain);
    vault
        .unlock_typed(&provider, secret, &keep)
        .map(|()| unlocked)
        .map_err(refused)
}

/// A method of the `secrets` namespace, whatever it needs.
pub(crate) fn run(
    vault: &Arc<dyn Vault>,
    person: Option<&dyn Person>,
    control: &ControlCall,
) -> ControlReply {
    let reply = match control.method.as_str() {
        "set" => set(&**vault, person, control),
        "unlock" => unlock(&**vault, person, control),
        _ => call(&**vault, control),
    };
    match reply {
        Ok(reply) | Err(reply) => reply,
    }
}
