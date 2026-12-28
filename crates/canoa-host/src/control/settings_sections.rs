//! `settings/sections`, `settings/section_get` and `settings/section_set`: the sections of Settings the loaded providers offer, and
//! the values of each. Nothing here names a section: a row is one `settings_section` provider the host carries or canoa.cfg's
//! entries and extensions load, so the application draws a form for each from what its provider says of it.

use std::cell::OnceCell;
use std::collections::BTreeSet;
use std::path::Path;
use std::sync::Arc;

use canoa::settings_section::{MAX_VALUES, SECRET_PLACEHOLDER, Stored};
use coqui_acp_api::guatiao::{FromValue, Secret};
use serde::Serialize;
use serde_json::{Map, Value, json};
use zeroize::Zeroizing;

use super::files::Files;
use super::params::read;
use super::{Caller, NOT_FOUND, REFUSED, bad, text_param};
use crate::config::Config;
use crate::secrets::vault::Vault;
use crate::settings_sections::{Section, SectionCatalog};

type Outcome = Result<Value, (i32, String)>;

/// The table of canoa.cfg the values of a section kept there are in, one table for each section.
pub(crate) const TABLE: &str = "settings";

/// `{"sections": [...]}` for `{language?}` (the person's, as `es`; English when it is none or the provider has no words in it): each with its `id`, `title`, `help`, `icon`, `group`, `under`, `keywords`, `origin` (`bundled`, or the
/// name of the entry or extension that loads it), `stored` (`config` or `provider`), its form's `schema` and `form`, and its `collection` (the lists a service's
/// control methods manage: `list`, `add`, `remove`, `test`, `items`, `kinds`, `kind_member` and the words it says), null when it has none.
///
/// With `all` false only the application's own pages are listed: the names, headings and icons of the preferences it draws itself,
/// and none of what a provider adds.
pub(crate) fn list(catalog: &SectionCatalog, all: bool, language: &str) -> Value {
    json!({
        "sections": catalog
            .list()
            .iter()
            .filter(|section| all || section.is_built_in())
            .map(|section| section.json(language))
            .collect::<Vec<_>>()
    })
}

/// What `settings/section_input` takes. Nothing else is read: a `request` the caller makes up is refused, never trusted.
#[derive(FromValue)]
#[map(crate = ::coqui_acp_api::guatiao, deny_unknown_fields)]
struct InputParams {
    /// The section whose collection holds the row.
    id: String,
    /// The row.
    name: String,
    /// The row's kind.
    kind: Option<String>,
    /// Which of the kind's inputs this is.
    input: String,
    /// Its value: a file's bytes in base64, or the confidential text.
    value: Secret<String>,
}

/// The request an input arrived on, as the host verified it and nothing the caller said.
#[derive(Serialize)]
struct Verified<'a> {
    /// The key that sent it (its id), or `owner` for the application's own link.
    peer: &'a str,
    /// The link it came on, when it came on one.
    #[serde(skip_serializing_if = "Option::is_none")]
    link: Option<u64>,
}

/// What a section's `input` method is asked with.
#[derive(Serialize)]
struct InputCall<'a> {
    name: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    kind: Option<&'a str>,
    input: &'a str,
    value: &'a str,
    request: Verified<'a>,
}

/// `settings/section_input` `{id, name, kind?, input, value}`: one input of a row of the collection of section `id` (a file of the
/// person's own device, or something confidential), handed to the section's `input` method with the request the host verified (the
/// key and the link) and nothing of the row's settings. It is not part of any settings write. The service's answer or refusal is
/// passed on as it is; a refusal of the host's own holds no value.
// typed-boundary: free-form the service's answer is passed on unread; the params are read through `read`
pub(crate) fn input(
    catalog: &SectionCatalog,
    caller: &Caller,
    link: Option<u64>,
    params: &Value,
    call: &dyn Fn(&str, &Value) -> Outcome,
) -> Outcome {
    let InputParams {
        id,
        name,
        kind,
        input,
        value,
    } = read("settings/section_input", params)?;
    let found = catalog
        .by_id(&id)
        .ok_or_else(|| (NOT_FOUND, format!("this host has no settings section {id}")))?;
    let method = found
        .info()
        .collection
        .as_ref()
        .and_then(|collection| collection.input.clone())
        .ok_or_else(|| {
            (
                REFUSED,
                format!("the section {id} takes no inputs apart from its form"),
            )
        })?;
    let asked = serde_json::to_value(InputCall {
        name: &name,
        kind: kind.as_deref(),
        input: &input,
        value: value.expose(),
        request: Verified {
            peer: caller.key().unwrap_or("owner"),
            link,
        },
    })
    .map_err(|error| (REFUSED, error.to_string()))?;
    call(&method, &asked)
}

fn section<'a>(catalog: &'a SectionCatalog, params: &Value) -> Result<Section<'a>, (i32, String)> {
    let id = text_param(params, "id")?.ok_or_else(|| bad("id is needed"))?;
    catalog
        .by_id(id)
        .ok_or_else(|| (NOT_FOUND, format!("this host has no settings section {id}")))
}

fn schema_of(section: &Section<'_>) -> crate::forms::Doc {
    crate::forms::Doc::maybe(section.info().schema.as_ref())
}

/// Where the secret values of a section kept in canoa.cfg rest: named secrets of the provider `[secrets] accounts` chooses (the
/// operating system's store by default), never the file. A secret is the name `settings/ID/MEMBER`, asked of the provider each time.
pub(crate) struct Keeper<'a> {
    config: &'a Config,
    home: Option<&'a Path>,
    #[cfg(test)]
    pub(super) refuse_pairs: bool,
    opened: OnceCell<Result<(Arc<Vault>, String), String>>,
}

static RECEIPTS: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// What starts a record that holds a secret together with the destination it was given for. One record, so a write that fails
/// leaves the pair that was there and one that succeeds has the new pair.
const PAIR: char = '\u{2}';

/// The destination a record holds, when it holds one, and the secret.
fn parts(record: &str) -> (Option<&str>, &str) {
    record
        .strip_prefix(PAIR)
        .and_then(|rest| rest.split_once(PAIR))
        .map_or((None, record), |(note, value)| (Some(note), value))
}

fn secret_of(record: Zeroizing<String>) -> Zeroizing<String> {
    Zeroizing::new(parts(&record).1.to_owned())
}

/// What a person is shown of the secret `name`: for one a section or a notifier keeps, the secret without the address it was
/// typed for.
pub(crate) fn shown_to_person(name: &str, value: Zeroizing<String>) -> Zeroizing<String> {
    if name.starts_with("settings/") || name.starts_with("notifiers/") {
        secret_of(value)
    } else {
        value
    }
}

impl<'a> Keeper<'a> {
    /// The keeper for `config` under the host's `home`; nothing is asked of the provider until a secret is.
    pub(crate) fn new(config: &'a Config, home: Option<&'a Path>) -> Self {
        Self {
            config,
            home,
            #[cfg(test)]
            refuse_pairs: false,
            opened: OnceCell::new(),
        }
    }

    fn open(&self) -> Result<&(Arc<Vault>, String), String> {
        self.opened
            .get_or_init(|| {
                let home = self
                    .home
                    .ok_or("this host has no home to keep a secret in")?;
                crate::accounts::keeping(self.config, home, &|service| {
                    crate::accounts::store::probe(service)
                })
                .map(|(vault, entry, _)| (vault, entry))
                .map_err(|error| error.0)
            })
            .as_ref()
            .map_err(Clone::clone)
    }

    fn name(section: &str, member: &str) -> String {
        format!("settings/{section}/{member}")
    }

    /// The secret `member` of `section`, or `None` when none is kept.
    fn get(&self, section: &str, member: &str) -> Result<Option<Zeroizing<String>>, String> {
        let (vault, entry) = self.open()?;
        Ok(vault
            .get_in(entry, &Self::name(section, member))?
            .map(secret_of)
            .filter(|value| !value.is_empty()))
    }

    /// The secret kept under `name`, or `None` when none is kept.
    pub(crate) fn get_named(&self, name: &str) -> Result<Option<Zeroizing<String>>, String> {
        Ok(self
            .record(name)?
            .map(secret_of)
            .filter(|value| !value.is_empty()))
    }

    fn record(&self, name: &str) -> Result<Option<Zeroizing<String>>, String> {
        let (vault, entry) = self.open()?;
        vault.get_in(entry, name)
    }

    /// Keeps `value` under `name`.
    pub(crate) fn put_named(&self, name: &str, value: &str) -> Result<(), String> {
        let (vault, entry) = self.open()?;
        vault.put_in(entry, name, value)
    }

    /// Forgets the secret under `name`.
    pub(crate) fn forget_named(&self, name: &str) -> Result<(), String> {
        let (vault, entry) = self.open()?;
        vault.forget_in(entry, name)
    }

    /// Why the secret under `name` is not for `destination`: what differs from where it was given for. `None` when it is for
    /// there, when nothing says where yet, or when there is none.
    pub(crate) fn moved(
        &self,
        name: &str,
        destination: &canoa::destination::Destination,
    ) -> Result<Option<canoa::destination::Refused>, String> {
        let Some(record) = self.record(name)? else {
            return Ok(None);
        };
        let Some(note) = parts(&record).0 else {
            return Ok(None);
        };
        let before = serde_json::from_str::<canoa::destination::Destination>(note)
            .map_err(|why| why.to_string())?;
        Ok(
            canoa::destination::changed(&before, destination).map(|setting| {
                canoa::destination::refusal(name.rsplit('/').next().unwrap_or(name), setting)
            }),
        )
    }

    /// Reads a saved secret only at the destination kept with it. A secret with none takes this one, at its first use.
    pub(crate) fn read_for(
        &self,
        name: &str,
        destination: &canoa::destination::Destination,
    ) -> Result<Option<String>, String> {
        let _guard = RECEIPTS
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(refused) = self.moved(name, destination)? {
            return Err(refused.to_string());
        }
        let Some(record) = self.record(name)? else {
            return Ok(None);
        };
        let (note, secret) = parts(&record);
        if secret.is_empty() {
            return Ok(None);
        }
        if note.is_none() {
            self.put_pair(name, secret, destination)?;
        }
        Ok(Some(secret.to_owned()))
    }

    /// Pairs newly entered text with the address the person saw.
    pub(crate) fn put_for(
        &self,
        name: &str,
        text: &str,
        destination: &canoa::destination::Destination,
    ) -> Result<(), String> {
        let _guard = RECEIPTS
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        self.put_pair(name, text, destination)
    }

    fn put_pair(
        &self,
        name: &str,
        text: &str,
        destination: &canoa::destination::Destination,
    ) -> Result<(), String> {
        let note = serde_json::to_string(destination).map_err(|why| why.to_string())?;
        #[cfg(test)]
        if self.refuse_pairs {
            return Err("the store is full".to_owned());
        }
        let record = Zeroizing::new(format!("{PAIR}{note}{PAIR}{text}"));
        self.put_named(name, &record)
    }

    fn put(&self, section: &str, member: &str, value: &str) -> Result<(), String> {
        let (vault, entry) = self.open()?;
        vault.put_in(entry, &Self::name(section, member), value)
    }

    fn forget(&self, section: &str, member: &str) -> Result<(), String> {
        let (vault, entry) = self.open()?;
        vault.forget_in(entry, &Self::name(section, member))
    }
}

fn filled(value: &Value) -> bool {
    !(value.is_null() || value.as_str().is_some_and(str::is_empty))
}

/// The secrets a section kept in canoa.cfg (an earlier host did) are moved to the named secrets the first time it is read and taken out
/// of the file; one that cannot be moved stays where it was. Why, when a secret could not be asked or moved.
fn move_secrets(
    section: &Section<'_>,
    files: &Files,
    keeper: &Keeper<'_>,
    secrets: &BTreeSet<String>,
) -> Result<(), String> {
    let id = &section.info().id;
    let legacy: Vec<(String, String)> = held(section, files)
        .map_err(|(_, why)| why)?
        .into_iter()
        .filter(|(key, value)| secrets.contains(key) && filled(value))
        .filter_map(|(key, value)| value.as_str().map(|text| (key, text.to_owned())))
        .collect();
    if legacy.is_empty() {
        return Ok(());
    }
    for (key, value) in &legacy {
        keeper.put(id, key, value)?;
    }
    files
        .hidden_update(TABLE, |current| {
            let mut table = current.as_object().cloned().unwrap_or_default();
            if let Some(Value::Object(mut mine)) = table.remove(id) {
                for (key, _) in &legacy {
                    mine.remove(key);
                }
                if !mine.is_empty() {
                    table.insert(id.clone(), Value::Object(mine));
                }
            }
            Ok(if table.is_empty() {
                Value::Null
            } else {
                Value::Object(table)
            })
        })
        .map_err(|(_, why)| why)
}

/// What the section holds now. Every secret the schema marks, at any depth, is answered as [`SECRET_PLACEHOLDER`] when it is set and
/// left out when it is not, so no answer holds a secret's text. A secret the provider cannot answer for is not shown, and
/// `secrets_problem` says why.
pub(crate) fn get(
    catalog: &SectionCatalog,
    files: &Files,
    keeper: &Keeper<'_>,
    params: &Value,
) -> Outcome {
    let section = section(catalog, params)?;
    let id = section.info().id.clone();
    let stored = section.info().stored;
    let schema = schema_of(&section);
    let secrets = schema.secrets();
    let mut problem = None;
    if stored == Stored::Config
        && !secrets.is_empty()
        && let Err(why) = move_secrets(&section, files, keeper, &secrets)
    {
        problem = Some(why);
    }
    let mut whole = held(&section, files)?;
    // A secret held as nothing is not set: only a set one shows the placeholder.
    whole.retain(|key, value| !secrets.contains(key) || filled(value));
    if stored == Stored::Config {
        for key in &secrets {
            match keeper.get(&id, key) {
                Ok(Some(_)) => {
                    whole.insert(key.clone(), Value::Null);
                }
                Ok(None) => {}
                Err(why) => problem = problem.or(Some(why)),
            }
        }
    }
    let values = schema
        .redact(&whole)
        .map_err(|why| (REFUSED, format!("{id}: {why}")))?;
    let mut answer = json!({"id": id, "values": values});
    if let Some(why) = problem {
        answer["secrets_problem"] = json!(why);
    }
    Ok(answer)
}

/// The values the section is kept with, a secret included.
fn held(section: &Section<'_>, files: &Files) -> Result<Map<String, Value>, (i32, String)> {
    match section.info().stored {
        Stored::Config => Ok(files
            .hidden_section(TABLE)?
            .and_then(|table| table.get(&section.info().id).cloned())
            .and_then(|value| value.as_object().cloned())
            .unwrap_or_default()),
        Stored::Provider => {
            let value = section.read().map_err(|why| (REFUSED, why))?;
            match guatiao_serde::adapt::from_value::<Value>(&value) {
                Ok(Value::Object(values)) => Ok(values),
                _ => Err((
                    REFUSED,
                    "its provider did not answer a JSON object".to_owned(),
                )),
            }
        }
    }
}

/// Keeps `values` for the section after checking them against its schema. A secret the schema marks is sent as [`SECRET_PLACEHOLDER`]
/// to keep what is stored, as text to replace it, and left out (or null, or empty) to forget it. For a section kept in canoa.cfg the
/// top-level secrets go to the named secrets and the file holds the rest; a section its provider keeps is handed all of them. A
/// placeholder where nothing is stored is refused.
pub(crate) fn set(
    rule: canoa::destination::Keep,
    catalog: &SectionCatalog,
    files: &Files,
    keeper: &Keeper<'_>,
    params: &Value,
) -> Outcome {
    let section = section(catalog, params)?;
    let id = section.info().id.clone();
    let mut submitted = match params.get("values") {
        Some(Value::Object(map)) => map.clone(),
        None | Some(Value::Null) => Map::new(),
        Some(_) => return Err(bad("values is an object")),
    };
    let schema = schema_of(&section);
    let members = schema.members();
    let secrets = schema.secrets();
    if let Some(unknown) = submitted.keys().find(|key| !members.contains(*key)) {
        return Err(bad(&format!("{unknown} is not a setting of {id}")));
    }
    let stored = section.info().stored;
    let previous = held(&section, files)?;
    schema
        .check_kept(rule, &submitted, &previous)
        .map_err(|why| bad(&why.wire()))?;
    if rule == canoa::destination::Keep::Settings {
        canoa::destination::check_named(
            &Value::Object(previous.clone()),
            &Value::Object(submitted.clone()),
        )
        .map_err(|why| (REFUSED, why.wire()))?;
    }
    if stored == Stored::Config && !secrets.is_empty() {
        // What an earlier host kept in the file is moved first, so replacing the section's table never drops it.
        move_secrets(&section, files, keeper, &secrets)
            .map_err(|why| (REFUSED, format!("{id}: {why}")))?;
    }
    let is_placeholder =
        |value: Option<&Value>| value.and_then(Value::as_str) == Some(SECRET_PLACEHOLDER);
    // What the placeholders stand for: what the section holds now and, for the top-level secrets of a section kept in canoa.cfg, what
    // the keeper holds.
    let prior_destination = schema
        .destination(&id, &previous)
        .map_err(|why| bad(&why))?;
    let mut was = previous;
    // A secret the keeper cannot answer for is neither kept nor forgotten, and is left out of the check.
    let mut unreadable = BTreeSet::new();
    if stored == Stored::Config {
        was.retain(|key, _| !secrets.contains(key));
        for key in &secrets {
            if is_placeholder(submitted.get(key)) {
                let name = Keeper::name(&id, key);
                if let Ok(Some(refused)) = keeper.moved(&name, &prior_destination) {
                    return Err((REFUSED, refused.wire()));
                }
                // A store that cannot be read leaves the secret as it is, below.
                if let Err(why) = keeper.read_for(&name, &prior_destination) {
                    tracing::warn!(
                        setting = key.as_str(),
                        "where a secret goes was not kept: {why}"
                    );
                }
            }
            match keeper.get(&id, key) {
                Ok(Some(kept)) => {
                    was.insert(key.clone(), Value::String(kept.to_string()));
                }
                Ok(None) => {}
                Err(_) => {
                    // A text typed is refused when it cannot be kept; anything else leaves the secret as it is.
                    if !submitted
                        .get(key)
                        .is_some_and(|value| filled(value) && !is_placeholder(Some(value)))
                    {
                        unreadable.insert(key.clone());
                    }
                }
            }
        }
    }
    for key in &unreadable {
        submitted.remove(key);
    }
    let mut kept = schema.unredact(&submitted, &was).map_err(|why| bad(&why))?;
    // A top-level secret the form left out, or left null or empty, is not one: it is forgotten.
    kept.retain(|key, value| !secrets.contains(key) || filled(value));
    if serde_json::to_vec(&kept).map_or(usize::MAX, |bytes| bytes.len()) > MAX_VALUES {
        return Err((
            REFUSED,
            format!("a section keeps at most {MAX_VALUES} bytes"),
        ));
    }
    crate::forms::check(section.info().schema.as_ref(), &kept)
        .map_err(|why| (REFUSED, format!("{id}: {why}")))?;
    let destination = schema.destination(&id, &kept).map_err(|why| bad(&why))?;
    match stored {
        Stored::Config => {
            let mut file = kept;
            let mut typed = Vec::new();
            let mut forgotten = Vec::new();
            for key in &secrets {
                let now = file.remove(key);
                if unreadable.contains(key) {
                    continue;
                }
                let before = was.get(key).and_then(Value::as_str);
                match now.as_ref().and_then(Value::as_str) {
                    Some(text) if !is_placeholder(submitted.get(key)) => {
                        typed.push((key.clone(), text.to_owned()))
                    }
                    Some(_) => {}
                    None if before.is_some() => forgotten.push(key.clone()),
                    None => {}
                }
            }
            for (key, value) in &typed {
                keeper
                    .put_for(&Keeper::name(&id, key), value, &destination)
                    .map_err(|why| {
                        (
                            REFUSED,
                            format!("{id}: the secret {key} was not kept: {why}"),
                        )
                    })?;
            }
            files.hidden_update(TABLE, |current| {
                let mut table = current.as_object().cloned().unwrap_or_default();
                if file.is_empty() {
                    table.remove(&id);
                } else {
                    table.insert(id.clone(), Value::Object(file));
                }
                Ok(if table.is_empty() {
                    Value::Null
                } else {
                    Value::Object(table)
                })
            })?;
            for key in &forgotten {
                keeper.forget(&id, key).map_err(|why| {
                    (
                        REFUSED,
                        format!("{id}: the secret {key} was not forgotten: {why}"),
                    )
                })?;
            }
        }
        Stored::Provider => {
            let value = guatiao_serde::from_serde(Value::Object(kept))
                .map_err(|why| (REFUSED, why.to_string()))?;
            section
                .write(value)
                .map_err(|why| (REFUSED, format!("its provider refused: {why}")))?;
        }
    }
    Ok(json!({"id": section.info().id, "saved": true}))
}

#[cfg(test)]
mod tests;
