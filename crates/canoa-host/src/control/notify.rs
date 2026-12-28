//! `notify/*`: who the host tells about what happens, and how. `notify/subscribe` and `notify/attended` belong to the window's link
//! (see [`Link`]); the others read the catalog of events and the notifiers, send a test notice, and keep a notifier's secrets.
//! Writes of the routes and of the entries go through `config/change`, which is how every other table is written.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "links and JSON answers are std's"
)]

use std::collections::BTreeSet;
use std::sync::{Arc, Mutex, PoisonError};

use canoa::config_store::Key;
use serde_json::{Map, Value, json};

use super::settings_sections::Keeper;
use super::{BAD_PARAMS, NOT_FOUND, REFUSED, bad, text_param};
use crate::notify::desktop::LinkState;
use crate::notify::directory::{Directory, secret_name};
use crate::notify::{Hub, events};

type Outcome = Result<Value, (i32, String)>;

/// The methods of a window's link that need the link itself: it is what the `desktop` notifier pushes notices on, and what says
/// which session the person is looking at.
pub(crate) fn is_link_method(method: &str) -> bool {
    matches!(method, "notify/subscribe" | "notify/attended")
}

/// Whether `method` subscribes a link to `asks/changed` pushes alone (`asks/watch`).
pub(crate) fn is_asks_watch(method: &str) -> bool {
    method == "asks/watch"
}

/// What a link has asked of the notifications, ended with the link.
pub(crate) struct Link {
    hub: Option<Arc<Hub>>,
    state: Mutex<Option<Arc<LinkState>>>,
}

impl Link {
    pub(crate) fn new(hub: Option<Arc<Hub>>) -> Self {
        Self {
            hub,
            state: Mutex::new(None),
        }
    }

    /// `notify/subscribe` `{language?}` and `notify/attended` `{session?}`.
    pub(crate) fn call(&self, method: &str, params: &Value) -> Outcome {
        let hub = self.hub.as_ref().ok_or((
            REFUSED,
            "this host does not tell the person of events".to_owned(),
        ))?;
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        match method {
            "notify/subscribe" => {
                let language = text_param(params, "language")?.unwrap_or("en");
                match state.as_ref() {
                    Some(held) => {
                        *held.language.lock().unwrap_or_else(PoisonError::into_inner) =
                            language.to_owned();
                        held.receive_notices();
                    }
                    None => *state = Some(hub.subscribe(language)),
                }
                Ok(json!({}))
            }
            _ => {
                let session = text_param(params, "session")?.map(str::to_owned);
                let held = state
                    .as_ref()
                    .filter(|held| held.receives_notices())
                    .ok_or((
                        REFUSED,
                        "ask for notices with notify/subscribe first".to_owned(),
                    ))?;
                *held.attended.lock().unwrap_or_else(PoisonError::into_inner) = session;
                Ok(json!({}))
            }
        }
    }

    /// `asks/watch`: subscribes this link to `asks/changed` pushes alone, without desktop notices.
    pub(crate) fn watch_asks(&self) -> Result<(), (i32, String)> {
        let hub = self.hub.as_ref().ok_or((
            REFUSED,
            "this host does not tell the person of events".to_owned(),
        ))?;
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        match state.as_ref() {
            Some(held) => held.read_asks(true),
            None => *state = Some(hub.subscribe_asks()),
        }
        Ok(())
    }

    /// Says whether the key behind this link may read what the host's services give, for the services' own pushes. A link that has not
    /// subscribed has nothing to be told.
    pub(crate) fn read_services(&self, may_services: bool, may_asks: bool) {
        if let Some(state) = self
            .state
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .as_ref()
        {
            state.read_services(may_services);
            state.read_asks(may_asks);
        }
    }

    /// The lines waiting to be sent on the link.
    pub(crate) fn pending(&self) -> Vec<Vec<u8>> {
        self.state
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .as_ref()
            .map(|state| state.take())
            .unwrap_or_default()
    }
}

impl Drop for Link {
    fn drop(&mut self) {
        let state = self
            .state
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        if let (Some(hub), Some(state)) = (&self.hub, state) {
            hub.unsubscribe(&state);
        }
    }
}

fn no_hub() -> (i32, String) {
    (
        REFUSED,
        "this host does not tell the person of events".to_owned(),
    )
}

/// The secret of a row that is to be entered again, and the setting that caused it.
#[derive(serde::Serialize)]
struct EnterAgain<'a> {
    member: &'a str,
    setting: &'a str,
}

/// A notifier as Settings shows it.
fn row(
    hub: &Hub,
    directory: &Directory,
    name: &str,
    keeper: Option<&Keeper<'_>>,
    layer: Option<&str>,
) -> Value {
    let entry = directory.entry(name);
    let provider = entry.map_or(events::DESKTOP, |entry| entry.provider.as_str());
    let offered = directory.provider(provider);
    let mut state = match directory.resolve(name) {
        Ok(_) => "ready".to_owned(),
        Err(why) => why,
    };
    if name == events::DESKTOP && !hub.has_window() {
        state = "no window is open".to_owned();
    }
    let schema = offered.map_or_else(crate::forms::Doc::default, |offered| offered.schema());
    let secrets = schema.secrets();
    // A secret is shown as the placeholder when the keeper holds it and is not shown otherwise; the entry's own text is never an
    // answer.
    let mut whole: Map<String, Value> = entry
        .map(|entry| {
            entry
                .settings
                .to_json()
                .into_iter()
                .filter(|(key, _)| !secrets.contains(key))
                .collect()
        })
        .unwrap_or_default();
    for member in &secrets {
        let kept = keeper.is_some_and(|keeper| {
            keeper
                .get_named(&secret_name(name, member))
                .ok()
                .flatten()
                .is_some()
        });
        if kept {
            whole.insert(member.clone(), Value::Null);
        }
    }
    let settings = schema.redact(&whole).unwrap_or_default();
    // The secret that is to be entered again, as data a client words in its own language.
    let enter_again = entry.zip(keeper).and_then(|(entry, keeper)| {
        let destination = schema
            .destination(&entry.provider, &entry.settings.to_json())
            .ok()?;
        secrets.iter().find_map(|member| {
            keeper
                .moved(&secret_name(name, member), &destination)
                .ok()
                .flatten()
        })
    });
    let mut row = json!({
        "name": name,
        "provider": provider,
        "title": offered.map_or(provider, |offered| offered.info.title.as_str()),
        "help": offered.and_then(|offered| offered.info.help.clone()),
        "replies": offered.is_some_and(|offered| offered.info.replies),
        "state": state,
        "origin": layer,
        "removable": entry.is_some() && layer.is_none_or(|layer| layer == "own"),
        "settings": settings,
        "schema": schema,
        "form": offered.map_or_else(crate::forms::Form::default, |offered| offered.form()),
    });
    if let Some(refused) = enter_again {
        let again = EnterAgain {
            member: &refused.secret,
            setting: &refused.setting,
        };
        row["enter_again"] = serde_json::to_value(again).unwrap_or_default();
    }
    row
}

/// `{"notifiers": [...], "providers": [...]}`: every notifier by name (`desktop` first) and every provider an entry may choose.
pub(crate) fn notifiers(
    hub: Option<&Arc<Hub>>,
    store: Option<&dyn canoa::config_store::ConfigStore>,
    keeper: Option<&Keeper<'_>>,
) -> Outcome {
    let hub = hub.ok_or_else(no_hub)?;
    let directory = hub.directory().map_err(|why| (REFUSED, why))?;
    let rows: Vec<Value> = directory
        .names()
        .iter()
        .map(|name| {
            let layer = store
                .and_then(|store| {
                    store
                        .get(
                            Key::new(["notifications", "notifiers", name.as_str()]),
                            &crate::reach::host(),
                        )
                        .ok()
                })
                .and_then(|held| held.layer);
            row(hub, &directory, name, keeper, layer.as_deref())
        })
        .collect();
    let providers: Vec<Value> = directory
        .providers()
        .iter()
        .filter(|offered| offered.info.id != events::DESKTOP)
        .map(|offered| {
            json!({
                "id": offered.info.id, "title": offered.info.title, "help": offered.info.help,
                "replies": offered.info.replies, "origin": offered.origin,
                "schema": offered.schema(), "form": offered.form(),
            })
        })
        .collect();
    Ok(json!({"notifiers": rows, "providers": providers}))
}

/// `{"events": [...]}`: the catalog with the notifiers each event goes to.
pub(crate) fn events_of(hub: Option<&Arc<Hub>>) -> Outcome {
    let hub = hub.ok_or_else(no_hub)?;
    let directory = hub.directory().map_err(|why| (REFUSED, why))?;
    Ok(crate::notify::directory::routes_json(&directory))
}

/// `notify/test` `{name}`: a notice of the words "Test" to one notifier. A refusal is an answer, not an error.
pub(crate) fn test(hub: Option<&Arc<Hub>>, params: &Value) -> Outcome {
    let hub = hub.ok_or_else(no_hub)?;
    let name = text_param(params, "name")?.ok_or_else(|| bad("name is needed"))?;
    if !hub
        .directory()
        .is_ok_and(|directory| directory.names().iter().any(|each| each == name))
    {
        return Err((NOT_FOUND, format!("this host has no notifier {name}")));
    }
    Ok(match hub.test(name) {
        Ok(()) => json!({"ok": true}),
        Err(why) => json!({"ok": false, "why": why}),
    })
}

/// A configuration change binds a legacy token while the current entry still describes it.
// typed-boundary: free-form the configuration section contains provider-defined settings, checked against each notifier's schema
pub(super) fn before_change(
    directory: &Directory,
    keeper: &Keeper<'_>,
    rule: canoa::destination::Keep,
    params: &Value,
) -> Result<(), (i32, String)> {
    let next = &params["value"];
    for name in directory.names() {
        let Some(entry) = directory.entry(&name) else {
            continue;
        };
        let Some(offered) = directory.provider(&entry.provider) else {
            continue;
        };
        let schema = offered.schema();
        let mut original = entry.settings.to_json();
        let previous = schema
            .destination(&entry.provider, &original)
            .map_err(|why| bad(&why))?;
        let row = &next["notifiers"][name.as_str()];
        let mut values = row.as_object().cloned().unwrap_or_default();
        let provider = values.remove("provider");
        values.remove("origin");
        for member in schema.secrets() {
            let id = secret_name(&name, &member);
            if keeper
                .get_named(&id)
                .map_err(|why| (REFUSED, why))?
                .is_none()
            {
                continue;
            }
            // A secret kept with no destination takes the one of the entry as it is, before the entry changes.
            if keeper
                .moved(&id, &previous)
                .map_err(|why| (REFUSED, why))?
                .is_none()
            {
                keeper
                    .read_for(&id, &previous)
                    .map_err(|why| (REFUSED, why))?;
            }
            if row.is_null()
                || provider.as_ref().and_then(Value::as_str) != Some(entry.provider.as_str())
            {
                continue;
            }
            original.remove(&member);
            values.insert(
                member,
                Value::from(canoa::settings_section::SECRET_PLACEHOLDER),
            );
        }
        let next = schema
            .destination(&entry.provider, &values)
            .map_err(|why| bad(&why))?;
        if rule == canoa::destination::Keep::Settings && previous == next {
            schema
                .check_kept(rule, &values, &original)
                .map_err(|why| (REFUSED, why.wire()))?;
        }
    }
    Ok(())
}

/// `notify/keep` `{name, values?: {member: text}}`: keeps the sensitive members of the notifier entry `name`, which canoa.cfg never
/// holds, in the host's secrets. `values` is every sensitive member as the form holds it: the placeholder keeps what is kept, text
/// replaces it, and a member left out (or null, or empty) is forgotten. A placeholder where nothing is kept is refused.
pub(crate) fn keep(hub: Option<&Arc<Hub>>, keeper: &Keeper<'_>, params: &Value) -> Outcome {
    let hub = hub.ok_or_else(no_hub)?;
    let name = text_param(params, "name")?.ok_or_else(|| bad("name is needed"))?;
    let directory = hub.directory().map_err(|why| (REFUSED, why))?;
    let entry = directory
        .entry(name)
        .ok_or_else(|| (NOT_FOUND, format!("this host has no notifier entry {name}")))?;
    let schema = directory
        .provider(&entry.provider)
        .map_or_else(crate::forms::Doc::default, |offered| offered.schema());
    let secrets = schema.secrets();
    let mut submitted = match params.get("values") {
        Some(Value::Object(map)) => map.clone(),
        None | Some(Value::Null) => Map::new(),
        Some(_) => return Err(bad("values is an object")),
    };
    for (member, value) in &submitted {
        if !secrets.contains(member) {
            return Err((
                BAD_PARAMS,
                format!("{member} is not a sensitive setting of {name}"),
            ));
        }
        if !(value.is_null() || value.is_string()) {
            return Err(bad(&format!("{member} is text")));
        }
    }
    let filled = |value: Option<&Value>| {
        value.is_some_and(|value| !value.is_null() && value.as_str() != Some(""))
    };
    // What the placeholders stand for. A member the keeper cannot answer for is neither kept nor forgotten unless text is typed.
    let mut stored = Map::new();
    let mut unreadable = BTreeSet::new();
    for member in &secrets {
        match keeper.get_named(&secret_name(name, member)) {
            Ok(Some(text)) => {
                stored.insert(member.clone(), Value::String(text.to_string()));
            }
            Ok(None) => {}
            Err(_) => {
                let typed = submitted
                    .get(member)
                    .and_then(Value::as_str)
                    .is_some_and(|text| {
                        !text.is_empty() && text != canoa::settings_section::SECRET_PLACEHOLDER
                    });
                if !typed {
                    unreadable.insert(member.clone());
                }
            }
        }
    }
    for member in &unreadable {
        submitted.remove(member);
    }
    let destination = schema
        .destination(&entry.provider, &entry.settings.to_json())
        .map_err(|why| bad(&why))?;
    for member in &secrets {
        if submitted.get(member).and_then(Value::as_str)
            == Some(canoa::settings_section::SECRET_PLACEHOLDER)
        {
            let id = secret_name(name, member);
            if let Some(refused) = keeper
                .moved(&id, &destination)
                .map_err(|why| (REFUSED, why))?
            {
                return Err((REFUSED, refused.wire()));
            }
            keeper
                .read_for(&id, &destination)
                .map_err(|why| (REFUSED, why))?;
        }
    }
    let kept = schema
        .unredact(&submitted, &stored)
        .map_err(|why| bad(&why))?;
    let mut typed = Vec::new();
    let mut forgotten = Vec::new();
    for member in secrets
        .iter()
        .filter(|member| !unreadable.contains(*member))
    {
        let before = stored.get(member).and_then(Value::as_str);
        let now = kept.get(member);
        match now.and_then(Value::as_str).filter(|_| filled(now)) {
            Some(text)
                if submitted.get(member).and_then(Value::as_str)
                    != Some(canoa::settings_section::SECRET_PLACEHOLDER) =>
            {
                typed.push((member, text))
            }
            Some(_) => {}
            None if before.is_some() => forgotten.push(member),
            None => {}
        }
    }
    for (member, text) in typed {
        keeper
            .put_for(&secret_name(name, member), text, &destination)
            .map_err(|why| {
                (
                    REFUSED,
                    format!("{name}: the secret {member} was not kept: {why}"),
                )
            })?;
    }
    for member in forgotten {
        keeper
            .forget_named(&secret_name(name, member))
            .map_err(|why| {
                (
                    REFUSED,
                    format!("{name}: the secret {member} was not forgotten: {why}"),
                )
            })?;
    }
    Ok(json!({"name": name, "saved": true}))
}
