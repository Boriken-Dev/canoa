//! The settings that accompany a saved secret.
use crate::settings_section::SECRET_PLACEHOLDER;
use alloc::collections::{BTreeMap, BTreeSet};
use guatiao::schema::vocab::{X_DESTINATION, X_IDENTITY};
use serde_json::{Map, Value};

/// How much of a form must agree to keep a secret.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Keep {
    /// The person or a key that may read secrets.
    Destination,
    /// A key that may change settings.
    Settings,
}

/// A receipt contains only the provider and public address members, by path.
pub type Destination = BTreeMap<String, String>;

fn origin(text: &str) -> Option<String> {
    let url = url::Url::parse(text).ok()?;
    let host = url.host()?;
    let port = url
        .port_or_known_default()
        .map_or_else(String::new, |port| format!(":{port}"));
    Some(format!("{}://{host}{port}", url.scheme()))
}

/// The domain of a mail address, which is what a server is looked up by.
fn mail_domain(text: &str) -> Option<String> {
    let (person, domain) = text.trim().rsplit_once('@')?;
    let named = |part: &str| !part.is_empty() && !part.contains(['/', ':', '@']);
    (named(person) && named(domain)).then(|| domain.to_ascii_lowercase())
}

fn child(prefix: &str, key: &str) -> String {
    if prefix.is_empty() {
        key.to_owned()
    } else {
        format!("{prefix}.{key}")
    }
}

#[derive(Default)]
struct Form {
    addresses: Destination,
    servers: BTreeSet<String>,
    /// The domains of the mail addresses, by path: a server is looked up by one where the form names none.
    mail: Destination,
    settings: BTreeMap<String, Value>,
    secrets: Vec<String>,
    /// The sensitive members that hold something: a value, or the placeholder that stands for one.
    held: BTreeSet<String>,
}

/// The schemas a value may follow: the one given and every branch of an optional or alternative shape.
// typed-boundary: free-form the provider writes its schema
fn shapes<'a>(schema: &'a Value, found: &mut Vec<&'a Value>) {
    found.push(schema);
    for word in ["anyOf", "oneOf", "allOf"] {
        for branch in schema[word].as_array().into_iter().flatten() {
            shapes(branch, found);
        }
    }
}

/// The schemas of the member `name` of an object that follows one of `schemas`, open maps included. A pattern is not matched:
/// every pattern's schema may be the member's, so a mark under any of them counts.
// typed-boundary: free-form the provider writes its schema
fn member_shapes<'a>(schemas: &[&'a Value], name: &str) -> Vec<&'a Value> {
    let mut found = Vec::new();
    for schema in schemas {
        if let Some(own) = schema["properties"].get(name) {
            shapes(own, &mut found);
            continue;
        }
        for pattern in schema["patternProperties"]
            .as_object()
            .into_iter()
            .flatten()
        {
            shapes(pattern.1, &mut found);
        }
        if schema["additionalProperties"].is_object() {
            shapes(&schema["additionalProperties"], &mut found);
        }
    }
    found
}

/// What a wrapper that only says "this, or null", or holds a lone `allOf`, wraps: the wrappers `guatiao::schema::unredact`
/// reads through.
// typed-boundary: free-form the provider writes its schema
fn wrapped(schema: &Value) -> Option<&Value> {
    let typed = schema.get("type").is_some();
    if !typed && let Some([one, other]) = schema["anyOf"].as_array().map(Vec::as_slice) {
        let null = |arm: &Value| arm["type"] == "null" || arm.get("const") == Some(&Value::Null);
        let inner = match (null(one), null(other)) {
            (true, false) => Some(other),
            (false, true) => Some(one),
            _ => None,
        };
        if inner.is_some_and(Value::is_object) {
            return inner;
        }
    }
    let beside = ["type", "enum", "const", "anyOf", "oneOf"];
    match schema["allOf"].as_array().map(Vec::as_slice) {
        Some([only]) if beside.iter().all(|word| schema.get(word).is_none()) => Some(only),
        _ => None,
    }
}

/// Whether a member's schema says its value names the row it is in.
// typed-boundary: free-form the provider writes its schema
fn names_its_row(schema: &Value) -> bool {
    schema[X_IDENTITY] == true
        || schema["allOf"]
            .as_array()
            .is_some_and(|all| all.iter().any(names_its_row))
        || wrapped(schema).is_some_and(names_its_row)
}

/// The members that name a row of a list of `items`. They are found where `guatiao::schema::unredact` finds them and nowhere
/// else: a list it restores by position must not be checked by name.
// typed-boundary: free-form the provider writes its schema
fn identity_keys<'a>(mut items: &'a Value, found: &mut BTreeSet<&'a str>) {
    while let Some(inner) = wrapped(items) {
        items = inner;
    }
    let mut add = |object: &'a Value| {
        for (name, field) in object["properties"].as_object().into_iter().flatten() {
            if names_its_row(field) {
                found.insert(name);
            }
        }
    };
    let object = match &items["type"] {
        Value::String(kind) => kind == "object",
        Value::Array(kinds) => {
            kinds.iter().any(|kind| kind == "object")
                && kinds.iter().all(|kind| kind == "object" || kind == "null")
        }
        _ => false,
    };
    let untyped = items.get("type").is_none();
    // A tagged `oneOf` is a variant with `type: object` and with no `type` at all; an `anyOf` beside it is read first.
    let variant = items.get("x-variant-tag").is_some()
        && (object || untyped && items.get("anyOf").is_none() && items.get("oneOf").is_some());
    if variant {
        items["oneOf"]
            .as_array()
            .into_iter()
            .flatten()
            .for_each(add);
    } else if object {
        add(items);
    } else if untyped {
        for arm in items["anyOf"].as_array().into_iter().flatten() {
            identity_keys(arm, found);
        }
    }
}

/// Whether a value is something: null and empty are nothing.
// typed-boundary: free-form any setting's value
fn something(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::String(text) => !text.is_empty(),
        Value::Array(items) => !items.is_empty(),
        Value::Object(map) => !map.is_empty(),
        _ => true,
    }
}

fn shown_name(key: &str) -> bool {
    matches!(key, "title" | "display_name" | "displayName" | "label")
}

impl Form {
    // typed-boundary: free-form each key is a form member named by the provider's expanded schema
    fn read(schema: &Value, values: &Map<String, Value>) -> Self {
        let mut form = Self::default();
        let mut top = Vec::new();
        shapes(schema, &mut top);
        for (key, value) in values {
            form.visit(&member_shapes(&top, key), key, key, value, false);
        }
        for (path, domain) in core::mem::take(&mut form.mail) {
            // Beside a server it is only whose mail it is.
            if !form.servers.contains(level(&path)) {
                form.addresses.insert(path, domain);
            }
        }
        form
    }

    // typed-boundary: free-form nested object members and items are described by the provider
    fn visit(&mut self, schemas: &[&Value], path: &str, key: &str, value: &Value, marked: bool) {
        // The placeholder is a secret left as it was, wherever it stands and whatever the schema says.
        if value == SECRET_PLACEHOLDER {
            self.secrets.push(path.to_owned());
            self.held.insert(path.to_owned());
            return;
        }
        if schemas
            .iter()
            .any(|schema| schema["writeOnly"] == true || schema["x-sensitive"] == true)
        {
            if something(value) {
                self.held.insert(path.to_owned());
            }
            return;
        }
        // A mark that compares origins counts any change of a value that is no address of the web.
        let marked = marked
            || schemas
                .iter()
                .any(|schema| schema[X_DESTINATION] == true || schema[X_DESTINATION] == "origin");
        match value {
            Value::Object(map) => {
                for (name, item) in map {
                    self.visit(
                        &member_shapes(schemas, name),
                        &child(path, name),
                        name,
                        item,
                        marked,
                    );
                }
            }
            Value::Array(items) => {
                self.settings
                    .insert(path.to_owned(), Value::from(items.len()));
                let mut each = Vec::new();
                for schema in schemas {
                    shapes(&schema["items"], &mut each);
                }
                for (index, item) in items.iter().enumerate() {
                    self.visit(&each, &format!("{path}[{index}]"), key, item, marked);
                }
            }
            _ => {
                let words = schemas.iter().flat_map(|schema| {
                    ["title", "format", "x-widget"]
                        .iter()
                        .filter_map(|word| schema[*word].as_str())
                });
                let names: Vec<&str> = core::iter::once(key).chain(words).collect();
                let says = |words: &[&str]| {
                    names.iter().any(|name| {
                        name.split(|c: char| !c.is_alphanumeric())
                            .any(|part| words.iter().any(|word| part.eq_ignore_ascii_case(word)))
                    })
                };
                let address = says(&[
                    "upstream", "hosts", "host", "hostname", "port", "server", "address",
                    "endpoint", "provider", "backend", "ipv4", "ipv6",
                ]);
                let mail = says(&["email", "mail"]);
                if let Some(url) = value.as_str().and_then(origin) {
                    self.addresses.insert(path.to_owned(), url);
                    self.servers.insert(level(path).to_owned());
                } else if let Some(domain) = value.as_str().filter(|_| mail).and_then(mail_domain) {
                    self.mail.insert(path.to_owned(), domain);
                } else if (address || marked) && something(value) {
                    self.addresses.insert(path.to_owned(), value.to_string());
                    if address {
                        self.servers.insert(level(path).to_owned());
                    }
                }
                if !shown_name(key) || !value.is_string() {
                    self.settings.insert(path.to_owned(), value.clone());
                }
            }
        }
    }

    /// Leaves out what `other` holds a placeholder for: a secret is compared by nothing.
    fn without_secrets_of(&mut self, other: &Self) {
        for secret in &other.secrets {
            self.addresses.remove(secret);
            self.settings.remove(secret);
        }
    }
}

/// The path of the object a member stands in.
fn level(path: &str) -> &str {
    path.rfind(['.', '[']).map_or("", |at| &path[..at])
}

/// Whether a secret at `secret` is used where the one at `lost` stood, once that one is gone.
fn above(secret: &str, lost: &str) -> bool {
    let (high, low) = (level(secret), level(lost));
    high != low
        && (high.is_empty()
            || low
                .strip_prefix(high)
                .is_some_and(|rest| rest.starts_with(['.', '['])))
}

/// Collects the addresses of a form with references expanded.
// typed-boundary: free-form the provider defines each setting and each row in its schema
pub fn destination(provider: &str, schema: &Value, values: &Map<String, Value>) -> Destination {
    let mut addresses = Form::read(schema, values).addresses;
    addresses.insert("provider".to_owned(), provider.to_owned());
    addresses
}

/// The first different member of two receipts.
pub fn changed<'a, T: PartialEq>(
    before: &'a BTreeMap<String, T>,
    after: &'a BTreeMap<String, T>,
) -> Option<&'a str> {
    before
        .keys()
        .chain(after.keys())
        .find(|key| before.get(*key) != after.get(*key))
        .map(String::as_str)
}

/// Why a save that leaves a saved secret where it is was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Why {
    /// Something the secret goes by changed: it is entered again.
    Changed,
    /// The secret is only named there: the change is for the person, or for a key that may read secrets.
    Named,
}

/// A refusal: the secret's field, the setting that caused it and why. Neither is a value. Its [`core::fmt::Display`] is the
/// sentence a person reads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Refused {
    /// The path of the secret's member.
    pub secret: String,
    /// The path of the setting that caused it.
    pub setting: String,
    /// Why.
    pub why: Why,
}

/// What marks a refusal carried as text between the parts of a host, before a reply to a client is written.
const WIRE: &str = "\u{1}kept\u{1}";

impl core::fmt::Display for Refused {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        let (secret, setting) = (&self.secret, &self.setting);
        match self.why {
            Why::Changed => write!(f, "Enter {secret} again because {setting} changed."),
            Why::Named => write!(
                f,
                "Changing {setting} needs the owner's app or a key that may read secrets, because {secret} names a saved secret."
            ),
        }
    }
}

impl Refused {
    /// The refusal as text for a place that carries only text on its way to a reply, which [`Refused::from_wire`] reads back.
    /// It is never shown: what a person reads is its `Display`.
    #[must_use]
    pub fn wire(&self) -> String {
        let why = match self.why {
            Why::Changed => "changed",
            Why::Named => "named",
        };
        format!("{WIRE}{why}\u{1}{}\u{1}{}", self.secret, self.setting)
    }

    /// The refusal [`Refused::wire`] wrote, or `None` for any other text.
    #[must_use]
    pub fn from_wire(text: &str) -> Option<Self> {
        let mut parts = text.strip_prefix(WIRE)?.split('\u{1}');
        let why = match parts.next()? {
            "changed" => Why::Changed,
            "named" => Why::Named,
            _ => return None,
        };
        Some(Self {
            why,
            secret: parts.next()?.to_owned(),
            setting: parts.next()?.to_owned(),
        })
    }
}

/// The refusal of a secret that is to be entered again because of `setting`.
#[must_use]
pub fn refusal(secret: &str, setting: &str) -> Refused {
    Refused {
        secret: secret.to_owned(),
        setting: setting.to_owned(),
        why: Why::Changed,
    }
}

/// Whether the member `member` of a settings object, holding `value`, names a secret of the host's store rather than holding one.
/// The rule goes by the member's name (`…_secret`), by `{secret:ID}` in a text and by an `account` a provider is handed the key
/// of, until the schema of a setting can say it names a secret.
fn names_a_secret(member: &str, value: &str, of_a_provider: bool) -> bool {
    !value.is_empty()
        && value != SECRET_PLACEHOLDER
        && (member.ends_with("_secret")
            || value.contains("{secret:")
            || (of_a_provider && member == "account"))
}

/// One step from a document to a value in it.
#[derive(Clone)]
enum Step {
    Member(String),
    Item(usize),
}

fn path_of(steps: &[Step]) -> String {
    steps.iter().fold(String::new(), |path, step| match step {
        Step::Member(name) => child(&path, name),
        Step::Item(index) => format!("{path}[{index}]"),
    })
}

// typed-boundary: free-form any table of the configuration
fn at<'a>(mut value: &'a Value, steps: &[Step]) -> Option<&'a Value> {
    for step in steps {
        value = match step {
            Step::Member(name) => value.get(name)?,
            Step::Item(index) => value.get(*index)?,
        };
    }
    Some(value)
}

// typed-boundary: free-form any table of the configuration
fn find_names(value: &Value, steps: &mut Vec<Step>, found: &mut Vec<Vec<Step>>) {
    match value {
        Value::Object(map) => {
            for (name, item) in map {
                steps.push(Step::Member(name.clone()));
                find_names(item, steps, found);
                steps.pop();
            }
        }
        Value::Array(items) => {
            for (index, item) in items.iter().enumerate() {
                steps.push(Step::Item(index));
                find_names(item, steps, found);
                steps.pop();
            }
        }
        Value::String(_) => found.push(steps.clone()),
        _ => {}
    }
}

/// The first setting of `new` that differs from `old`, shown names aside. A placeholder stands for what was there.
// typed-boundary: free-form any table of the configuration
fn differs(old: &Value, new: &Value, steps: &mut Vec<Step>) -> Option<String> {
    if new == SECRET_PLACEHOLDER || (!something(old) && !something(new)) {
        return None;
    }
    match (old, new) {
        (Value::Object(before), Value::Object(after)) => {
            let names: BTreeSet<&String> = before.keys().chain(after.keys()).collect();
            names.into_iter().find_map(|name| {
                let (old, new) = (&old[name.as_str()], &new[name.as_str()]);
                if shown_name(name) && (old.is_string() || new.is_string()) {
                    return None;
                }
                steps.push(Step::Member(name.clone()));
                let found = differs(old, new, steps);
                steps.pop();
                found
            })
        }
        (Value::Array(before), Value::Array(after)) if before.len() == after.len() => before
            .iter()
            .zip(after)
            .enumerate()
            .find_map(|(index, (old, new))| {
                steps.push(Step::Item(index));
                let found = differs(old, new, steps);
                steps.pop();
                found
            }),
        _ => (old != new).then(|| path_of(steps)),
    }
}

/// The check of a save by a caller under [`Keep::Settings`] of anything that names a secret: `before` and `after` are the same
/// table (a whole file, a section or one entry) as it is and as it would be. The entry that names a secret is the object the
/// name stands in (above its `settings`, `source_settings`, `env` or `headers`): nothing of it but shown names may differ, so a
/// name is not written anew and an entry that names one is not renamed. An entry that names none is not looked at.
///
/// # Errors
///
/// [`Why::Named`], with the member that names the secret and the first setting that differs.
// typed-boundary: free-form any table of the configuration
pub fn check_named(before: &Value, after: &Value) -> Result<(), Refused> {
    let mut texts = Vec::new();
    find_names(after, &mut Vec::new(), &mut texts);
    for steps in texts {
        let mut holder = steps.clone();
        let mut member = String::new();
        while let Some(step) = holder.pop() {
            if let Step::Member(name) = step {
                member = name;
                break;
            }
        }
        while matches!(holder.last(), Some(Step::Member(name))
            if ["settings", "source_settings", "env", "headers"].contains(&name.as_str()))
        {
            holder.pop();
        }
        let Some(entry) = at(after, &holder) else {
            continue;
        };
        let of_a_provider =
            entry.get("provider").is_some() || entry["settings"].get("provider").is_some();
        let text = at(after, &steps)
            .and_then(Value::as_str)
            .unwrap_or_default();
        if !names_a_secret(&member, text, of_a_provider) {
            continue;
        }
        let was = at(before, &holder);
        // A row of a list may stand at another place once one before it is gone.
        let moved = matches!(holder.last(), Some(Step::Item(_)))
            && at(before, &holder[..holder.len() - 1])
                .and_then(Value::as_array)
                .is_some_and(|rows| {
                    rows.iter()
                        .any(|row| differs(row, entry, &mut Vec::new()).is_none())
                });
        if moved {
            continue;
        }
        let setting = match was.filter(|was| !was.is_null()) {
            None => Some("name".to_owned()),
            Some(was) => differs(was, entry, &mut Vec::new()),
        };
        if let Some(setting) = setting {
            return Err(Refused {
                secret: path_of(&steps[holder.len()..]),
                setting,
                why: Why::Named,
            });
        }
    }
    Ok(())
}

/// Checks the form before resolving any placeholder. Both forms use the same expanded schema.
// typed-boundary: free-form the provider defines each setting and each row in its schema
pub fn check_kept(
    rule: Keep,
    schema: &Value,
    stored: &Map<String, Value>,
    submitted: &Map<String, Value>,
) -> Result<(), Refused> {
    let new = Form::read(schema, submitted);
    let Some(secret) = new.secrets.first() else {
        return Ok(());
    };
    let mut old = Form::read(schema, stored);
    // A secret that is gone moves no address, yet the one above it is now used where it was.
    for lost in old.held.difference(&new.held) {
        if let Some(kept) = new.secrets.iter().find(|secret| above(secret, lost)) {
            return Err(refusal(kept, lost));
        }
    }
    old.without_secrets_of(&new);
    if let Some(key) = changed(&old.addresses, &new.addresses) {
        return Err(refusal(secret, key));
    }
    if rule == Keep::Settings
        && let Some(key) = changed(&old.settings, &new.settings)
    {
        return Err(refusal(secret, key));
    }
    let stored = Value::Object(stored.clone());
    let submitted = Value::Object(submitted.clone());
    for secret in new.secrets {
        check_rows(rule, schema, &stored, &submitted, &secret)?;
    }
    Ok(())
}

// typed-boundary: free-form the provider defines each setting and each row in its schema
fn check_rows(
    rule: Keep,
    schema: &Value,
    mut old: &Value,
    mut new: &Value,
    secret: &str,
) -> Result<(), Refused> {
    let mut schemas = Vec::new();
    shapes(schema, &mut schemas);
    for part in secret.split('.') {
        let mut pieces = part.split('[');
        let member = pieces.next().unwrap_or_default();
        old = &old[member];
        new = &new[member];
        schemas = member_shapes(&schemas, member);
        for piece in pieces {
            let index = piece
                .trim_end_matches(']')
                .parse::<usize>()
                .map_err(|_| refusal(secret, member))?;
            // An optional list is the list beside null, so the rows' schema may stand under a branch.
            let rows: Vec<&Value> = schemas
                .iter()
                .map(|schema| &schema["items"])
                .filter(|items| items.is_object())
                .collect();
            let mut each = Vec::new();
            let mut identity = BTreeSet::new();
            for items in &rows {
                shapes(items, &mut each);
                identity_keys(items, &mut identity);
            }
            if !identity.is_empty() {
                let submitted = &new[index];
                let named = |row: &Value| {
                    identity.iter().all(|key| {
                        let id = &submitted[*key];
                        (id.is_number() || id.as_str().is_some_and(|s| !s.trim().is_empty()))
                            && id == &row[*key]
                    })
                };
                let unique = |rows: &Value| {
                    rows.as_array()
                        .is_some_and(|rows| rows.iter().filter(|row| named(row)).count() == 1)
                };
                if !unique(old) || !unique(new) {
                    return Err(refusal(secret, member));
                }
                let stored_index = old
                    .as_array()
                    .and_then(|rows| rows.iter().position(named))
                    .ok_or_else(|| refusal(secret, member))?;
                old = &old[stored_index];
                if stored_index != index {
                    let stored = old.as_object().ok_or_else(|| refusal(secret, member))?;
                    let submitted = submitted
                        .as_object()
                        .ok_or_else(|| refusal(secret, member))?;
                    let any = rows.iter().map(|&items| items.clone()).collect();
                    let row =
                        Value::Object(Map::from_iter([("anyOf".to_owned(), Value::Array(any))]));
                    // Positional checks above cannot see an address moved from one named row to another.
                    return check_kept(rule, &row, stored, submitted)
                        .map_err(|why| refusal(secret, &why.setting));
                }
                new = submitted;
                schemas = each;
                continue;
            }
            let unique = ["id", "name", "host", "url", "address", "server"]
                .iter()
                .any(|&key| {
                    let id = &new[index][key];
                    (id.is_number() || id.as_str().is_some_and(|s| !s.trim().is_empty()))
                        && id == &old[index][key]
                        && [old, new].iter().all(|list| {
                            list.as_array().is_some_and(|rows| {
                                rows.iter().filter(|row| row[key] == *id).count() == 1
                            })
                        })
                });
            if !unique {
                return Err(refusal(secret, member));
            }
            old = &old[index];
            new = &new[index];
            schemas = each;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_mail_address_is_a_destination_by_its_domain_and_only_where_no_server_is_named() {
        let schema = json!({"properties": {"password": {"writeOnly": true}, "server": {"title": "Server"},
            "email": {"title": "Email address"}}});
        let save = |before: Value, after: Value| {
            let mut sent = after;
            sent["password"] = Value::from(SECRET_PLACEHOLDER);
            check_kept(
                Keep::Destination,
                &schema,
                before.as_object().expect("saved"),
                sent.as_object().expect("form"),
            )
        };
        let server = |email: &str| json!({"server": "mail.example.test", "email": email});
        let found = |email: &str| json!({"email": email});
        // The server named says where the password goes.
        assert_eq!(save(server("a@one.test"), server("a@two.test")), Ok(()));
        assert_eq!(
            save(json!({"server": "mail.example.test"}), server("a@one.test")),
            Ok(())
        );
        // With none, the server is looked up by the domain.
        assert_eq!(save(found("a@one.test"), found("b@ONE.test")), Ok(()));
        assert!(save(found("a@one.test"), found("a@two.test")).is_err());
        assert!(save(server("a@one.test"), found("a@one.test")).is_err());
        assert!(save(found("a@one.test"), server("a@one.test")).is_err());
    }

    #[test]
    fn kept_destination_compares_settings_for_a_key_and_origins_for_the_person() {
        let schema =
            json!({"properties":{"token":{"writeOnly":true},"gateway":{"format":"hostname"}}});
        let before = json!({"url":"https://one.example.test/a","gateway":"one","token":"sample","timeout":20});
        let mut sent = json!({"url":"https://one.example.test/b","gateway":"one","token":SECRET_PLACEHOLDER,"timeout":10});
        let save = |rule, settings: &Value| {
            check_kept(
                rule,
                &schema,
                before.as_object().expect("saved"),
                settings.as_object().expect("form"),
            )
        };
        assert!(save(Keep::Settings, &sent).is_err());
        assert_eq!(save(Keep::Destination, &sent), Ok(()));
        sent["gateway"] = Value::from("two");
        assert_eq!(
            save(Keep::Destination, &sent),
            Err(refusal("token", "gateway"))
        );
        sent["token"] = Value::from("fresh");
        assert_eq!(save(Keep::Settings, &sent), Ok(()));
        let note = destination("mail", &schema, before.as_object().expect("saved"));
        assert!(!note.values().any(|part| part.contains("sample")));
    }

    #[test]
    fn kept_destination_requires_a_unique_entry_for_each_saved_password() {
        let schema =
            json!({"properties":{"rows":{"items":{"properties":{"password":{"writeOnly":true}}}}}});
        let old =
            json!({"rows":[{"name":"one","password":"first"},{"name":"two","password":"second"}]});
        let mut sent = json!({"rows":[{"name":"one","password":SECRET_PLACEHOLDER},{"name":"two","password":SECRET_PLACEHOLDER}]});
        let save = |values: &Value| {
            check_kept(
                Keep::Destination,
                &schema,
                old.as_object().expect("old"),
                values.as_object().expect("form"),
            )
        };
        assert_eq!(save(&sent), Ok(()));
        sent["rows"][0]["name"] = Value::from("two");
        assert!(save(&sent).is_err());
        sent["rows"].as_array_mut().expect("list").swap(0, 1);
        assert!(save(&sent).is_err());
    }

    #[test]
    fn marked_trust_settings_bind_a_saved_password() {
        let schema = json!({"properties": {
            "password": {"writeOnly": true}, "tls": {"x-destination": true},
            "ca_file": {"x-destination": true}, "allow_plain": {"x-destination": true}
        }});
        let stored = json!({"password": "sample", "tls": true, "ca_file": "roots.pem", "allow_plain": false});
        for (key, value) in [
            ("tls", json!(false)),
            ("ca_file", json!("other.pem")),
            ("allow_plain", json!(true)),
        ] {
            let mut sent = stored.clone();
            sent["password"] = json!(SECRET_PLACEHOLDER);
            sent[key] = value;
            assert_eq!(
                check_kept(
                    Keep::Destination,
                    &schema,
                    stored.as_object().unwrap(),
                    sent.as_object().unwrap()
                ),
                Err(refusal("password", key))
            );
        }
    }

    #[test]
    fn a_marked_auth_setting_does_not_stand_in_for_a_mail_server() {
        let schema = json!({"properties": {
            "password": {"writeOnly": true}, "auth": {"x-destination": true},
            "email": {"title": "Email address"}
        }});
        let stored = json!({"password": "sample", "auth": "basic", "email": "ana@one.test"});
        let sent =
            json!({"password": SECRET_PLACEHOLDER, "auth": "basic", "email": "ana@two.test"});
        assert_eq!(
            check_kept(
                Keep::Destination,
                &schema,
                stored.as_object().unwrap(),
                sent.as_object().unwrap()
            ),
            Err(refusal("password", "email"))
        );
    }

    #[test]
    fn a_named_row_keeps_its_own_password_when_the_first_row_is_removed() {
        let schema = json!({"type": "object", "properties": {
            "server": {"type": "string", "x-destination": "origin"},
            "rows": {"type": "array", "items": {"type": "object", "properties": {
                "alias": {"type": "string", "x-identity": true},
                "password": {"type": "string", "writeOnly": true}
            }}}
        }});
        let stored = json!({"server": "https://one.test", "rows": [
            {"alias": "first", "password": "sample-one"},
            {"alias": "second", "password": "sample-two"}
        ]});
        let sent = json!({"server": "https://one.test", "rows": [
            {"alias": "second", "password": SECRET_PLACEHOLDER}
        ]});
        assert_eq!(
            check_kept(
                Keep::Destination,
                &schema,
                stored.as_object().unwrap(),
                sent.as_object().unwrap()
            ),
            Ok(())
        );
        let convert = |value: &Value| {
            guatiao_serde::adapt::to_value_in(value, guatiao::Alloc::rust()).unwrap()
        };
        let schema = convert(&schema);
        let kept = guatiao::schema::unredact(
            guatiao::schema::SchemaRef::new(&schema).unwrap(),
            &convert(&sent),
            &convert(&stored),
            SECRET_PLACEHOLDER,
        )
        .unwrap();
        let kept: Value = guatiao_serde::adapt::from_value(&kept).unwrap();
        assert_eq!(kept["rows"][0]["password"], "sample-two");
    }

    #[test]
    fn a_row_of_a_tagged_variant_without_a_type_is_found_by_its_name() {
        let arm = json!({"properties": {
            "kind": {"const": "key"},
            "alias": {"type": "string", "x-identity": true},
            "password": {"type": "string", "writeOnly": true}
        }});
        let schema = json!({"type": "object", "properties": {
            "rows": {"type": "array", "items": {"x-variant-tag": "kind", "oneOf": [arm]}}
        }});
        let stored = json!({"rows": [
            {"kind": "key", "alias": "first", "password": "sample-one"},
            {"kind": "key", "alias": "second", "password": "sample-two"}
        ]});
        let sent =
            json!({"rows": [{"kind": "key", "alias": "second", "password": SECRET_PLACEHOLDER}]});
        assert_eq!(
            check_kept(
                Keep::Destination,
                &schema,
                stored.as_object().unwrap(),
                sent.as_object().unwrap()
            ),
            Ok(())
        );
        let convert = |value: &Value| {
            guatiao_serde::adapt::to_value_in(value, guatiao::Alloc::rust()).unwrap()
        };
        let schema = convert(&schema);
        let kept = guatiao::schema::unredact(
            guatiao::schema::SchemaRef::new(&schema).unwrap(),
            &convert(&sent),
            &convert(&stored),
            SECRET_PLACEHOLDER,
        )
        .unwrap();
        let kept: Value = guatiao_serde::adapt::from_value(&kept).unwrap();
        assert_eq!(kept["rows"][0]["password"], "sample-two");
    }

    #[cfg(feature = "speech-builtin")]
    #[test]
    fn a_saved_key_stays_when_only_the_path_of_its_endpoint_changes() {
        use crate::speech::builtin::{EndpointSaySettings, EndpointSettings};
        use guatiao::Schema as _;

        let held = |value: &Value| {
            guatiao_serde::adapt::to_value_in(value, guatiao::Alloc::rust()).unwrap()
        };
        let stored = json!({"url": "https://speech.example.test/v1/a", "key": "sample"});
        for schema in [
            EndpointSettings::schema().unwrap(),
            EndpointSaySettings::schema().unwrap(),
        ] {
            let restored = |url: &str| {
                guatiao::schema::unredact(
                    guatiao::schema::SchemaRef::new(&schema).unwrap(),
                    &held(&json!({"url": url, "key": SECRET_PLACEHOLDER})),
                    &held(&stored),
                    SECRET_PLACEHOLDER,
                )
            };
            assert!(restored("https://speech.example.test/v2/a").is_ok());
            assert!(restored("https://other.example.test/v1/a").is_err());
        }
    }

    #[test]
    fn an_optional_list_of_named_rows_keeps_each_password_with_its_own_server() {
        // The list is optional and its rows name themselves; nothing here marks the server.
        let schema = json!({"properties": {"rows": {"anyOf": [{"type": "array", "items": {
            "type": "object", "properties": {
                "alias": {"anyOf": [{"type": "string", "x-identity": true}, {"type": "null"}]},
                "password": {"type": "string", "writeOnly": true}
            }}}, {"type": "null"}]}}});
        let stored = json!({"rows": [
            {"alias": "first", "host": "one.test", "password": "sample-one"},
            {"alias": "second", "host": "two.test", "password": "sample-two"}
        ]});
        let sent = |first: &str, second: &str| {
            json!({"rows": [
                {"alias": first, "host": "one.test", "password": SECRET_PLACEHOLDER},
                {"alias": second, "host": "two.test", "password": SECRET_PLACEHOLDER}
            ]})
        };
        let save = |values: &Value| {
            check_kept(
                Keep::Destination,
                &schema,
                stored.as_object().unwrap(),
                values.as_object().unwrap(),
            )
        };
        assert_eq!(save(&sent("first", "second")), Ok(()));
        // The rows are restored by name, so each password would go to the other row's server.
        assert!(save(&sent("second", "first")).is_err());
    }
}

#[cfg(test)]
mod saved_form_tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn saved_form_checks_every_placeholder() {
        let before = json!({"keys":{"work":"sample"},"url":"https://one.test"});
        let after = json!({"keys":{"work":SECRET_PLACEHOLDER},"url":"https://two.test"});
        assert!(
            check_kept(
                Keep::Destination,
                &Value::Null,
                before.as_object().expect("old"),
                after.as_object().expect("new")
            )
            .is_err()
        );
    }

    #[test]
    fn saved_form_keeps_map_and_optional_secrets_out_of_receipts() {
        let schema = json!({"properties":{"servers":{"additionalProperties":{"oneOf":[{"type":"null"},{"properties":{"host":{"writeOnly":true}}}]}},"keys":{"patternProperties":{".*":{"x-sensitive":true}}}}});
        let values =
            json!({"servers":{"one":{"host":"sample"}},"keys":{"work":"https://private.test"}});
        let form = Form::read(&schema, values.as_object().expect("map"));
        assert!(form.addresses.is_empty() && form.settings.is_empty());
    }

    #[test]
    fn saved_form_checks_which_servers_use_a_shared_key() {
        let schema = json!({"properties":{"api_key":{"writeOnly":true},"by_standard":{"additionalProperties":{"properties":{"api_key":{"writeOnly":true}}}}}});
        let old = json!({"api_key":"shared","by_standard":{"a":{"api_key":"own","base_url":"https://a.test"}}});
        for value in [Value::Null, json!("")] {
            let mut new = old.clone();
            new["api_key"] = Value::from(SECRET_PLACEHOLDER);
            new["by_standard"]["a"]["api_key"] = value;
            for rule in [Keep::Destination, Keep::Settings] {
                assert!(
                    check_kept(
                        rule,
                        &schema,
                        old.as_object().expect("old"),
                        new.as_object().expect("new")
                    )
                    .is_err()
                );
            }
        }
    }

    #[test]
    fn saved_form_refusal_travels_between_the_parts_and_reads_as_a_sentence() {
        let refused = refusal("token", "server");
        assert_eq!(Refused::from_wire(&refused.wire()), Some(refused));
        assert_eq!(Refused::from_wire("form.enterAgain|token|server"), None);
    }

    #[test]
    fn a_named_secret_keeps_its_entry_for_a_key_that_may_not_read_secrets() {
        let work = json!({"provider":"manual","title":"Work","settings":{"https_proxy":"proxy.test:8080","password_secret":"company"}});
        let before = json!({"network":{"routes":{"work":work,"other":work},"idle_seconds":5}});
        assert_eq!(check_named(&before, &before), Ok(()));
        let mut after = before.clone();
        after["network"]["idle_seconds"] = Value::from(9);
        after["network"]["routes"]["work"]["title"] = Value::from("Office");
        assert_eq!(check_named(&before, &after), Ok(()));
        after["network"]["routes"]["work"]["settings"]["https_proxy"] =
            Value::from("other.test:8080");
        let refused = check_named(&before, &after).expect_err("another proxy");
        assert_eq!(
            (
                refused.why,
                refused.secret.as_str(),
                refused.setting.as_str()
            ),
            (
                Why::Named,
                "settings.password_secret",
                "settings.https_proxy"
            )
        );
        let mut renamed = before.clone();
        renamed["network"]["routes"]["third"] = work.clone();
        assert!(
            check_named(&before, &renamed).is_err(),
            "a name written anew"
        );
        for entry in [
            json!({"provider":"p","account":"work","base_url":"https://two.test"}),
            json!({"url":"https://two.test","headers":{"a":"{secret:work}"}}),
            json!({"upstream":"two.test:1","identities":[{"hosts":["a.test"],"identity_secret":"id"}]}),
        ] {
            assert!(
                check_named(&json!({}), &json!({"x": entry})).is_err(),
                "{entry}"
            );
        }
        assert_eq!(
            check_named(&json!({}), &json!({"defaults":{"account":"work"}})),
            Ok(())
        );
        let rows = json!({"identities":[{"hosts":["a.test"],"identity_secret":"a"},{"hosts":["b.test"],"identity_secret":"b"}]});
        let left = json!({"identities":[{"hosts":["b.test"],"identity_secret":"b"}]});
        assert_eq!(check_named(&rows, &left), Ok(()));
    }

    #[test]
    fn saved_form_refusal_is_a_sentence() {
        assert_eq!(
            refusal("token", "server").to_string(),
            "Enter token again because server changed."
        );
    }
}
