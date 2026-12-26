//! The settings that accompany a saved secret.
use crate::settings_section::SECRET_PLACEHOLDER;
use alloc::collections::BTreeMap;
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
    settings: BTreeMap<String, Value>,
    secrets: Vec<String>,
}

impl Form {
    // typed-boundary: free-form each key is a form member named by the provider's expanded schema
    fn read(schema: &Value, values: &Map<String, Value>) -> Self {
        let mut form = Self::default();
        for (key, value) in values {
            form.visit(&schema["properties"][key], key, key, value);
        }
        form
    }

    // typed-boundary: free-form nested object members and items are described by the provider
    fn visit(&mut self, schema: &Value, path: &str, key: &str, value: &Value) {
        if schema["writeOnly"] == true || schema["x-sensitive"] == true {
            if value == SECRET_PLACEHOLDER {
                self.secrets.push(path.to_owned());
            }
            return;
        }
        match value {
            Value::Object(map) => {
                for (name, item) in map {
                    self.visit(&schema["properties"][name], &child(path, name), name, item);
                }
            }
            Value::Array(items) => {
                self.settings
                    .insert(path.to_owned(), Value::from(items.len()));
                for (index, item) in items.iter().enumerate() {
                    self.visit(&schema["items"], &format!("{path}[{index}]"), key, item);
                }
            }
            _ => {
                let label = schema["title"].as_str().unwrap_or_default();
                let format = schema["format"].as_str().unwrap_or_default();
                let hint = schema["x-widget"].as_str().unwrap_or_default();
                let address = [key, label, format, hint].iter().any(|name| {
                    name.split(|c: char| !c.is_alphanumeric()).any(|part| {
                        [
                            "upstream", "hosts", "host", "hostname", "port", "server", "address",
                            "endpoint", "provider", "backend", "ipv4", "ipv6",
                        ]
                        .iter()
                        .any(|word| part.eq_ignore_ascii_case(word))
                    })
                });
                if let Some(url) = value.as_str().and_then(origin) {
                    self.addresses.insert(path.to_owned(), url);
                } else if address && !value.is_null() {
                    self.addresses.insert(path.to_owned(), value.to_string());
                }
                if !matches!(key, "title" | "display_name" | "displayName" | "label")
                    || !value.is_string()
                {
                    self.settings.insert(path.to_owned(), value.clone());
                }
            }
        }
    }
}

/// Collects the addresses of a form with references expanded.
// typed-boundary: free-form the provider defines each setting and each row in its schema
pub fn destination(provider: &str, schema: &Value, values: &Map<String, Value>) -> Destination {
    let mut addresses = Form::read(schema, values).addresses;
    addresses.insert("$provider".to_owned(), provider.to_owned());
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

/// A form refusal carries the two field paths, with no values.
pub fn refusal(secret: &str, setting: &str) -> String {
    format!("form.enterAgain|{secret}|{setting}")
}

/// Checks the form before resolving any placeholder. Both forms use the same expanded schema.
// typed-boundary: free-form the provider defines each setting and each row in its schema
pub fn check_kept(
    rule: Keep,
    schema: &Value,
    stored: &Map<String, Value>,
    submitted: &Map<String, Value>,
) -> Result<(), String> {
    let new = Form::read(schema, submitted);
    let Some(secret) = new.secrets.first() else {
        return Ok(());
    };
    let old = Form::read(schema, stored);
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
        check_rows(&stored, &submitted, &secret)?;
    }
    Ok(())
}

// typed-boundary: free-form the provider defines each setting and each row in its schema
fn check_rows(mut old: &Value, mut new: &Value, secret: &str) -> Result<(), String> {
    for part in secret.split('.') {
        let mut pieces = part.split('[');
        let member = pieces.next().unwrap_or_default();
        old = &old[member];
        new = &new[member];
        for piece in pieces {
            let index = piece
                .trim_end_matches(']')
                .parse::<usize>()
                .map_err(|_| refusal(secret, member))?;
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
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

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
}

#[cfg(test)]
mod saved_form_tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn saved_form_checks_every_placeholder() {
        let before = json!({"keys":{"work":"sample"},"url":"https://one.test"});
        let after = json!({"keys":{"work":SECRET_PLACEHOLDER},"url":"https://two.test"});
        assert!(check_kept(Keep::Destination,&Value::Null,before.as_object().expect("old"),after.as_object().expect("new")).is_err());
    }

    #[test]
    fn saved_form_keeps_map_and_optional_secrets_out_of_receipts() {
        let schema = json!({"properties":{"servers":{"additionalProperties":{"oneOf":[{"type":"null"},{"properties":{"host":{"writeOnly":true}}}]}},"keys":{"patternProperties":{".*":{"x-sensitive":true}}}}});
        let values = json!({"servers":{"one":{"host":"sample"}},"keys":{"work":"https://private.test"}});
        let form = Form::read(&schema,values.as_object().expect("map"));
        assert!(form.addresses.is_empty() && form.settings.is_empty());
    }

    #[test]
    fn saved_form_checks_which_servers_use_a_shared_key() {
        let schema = json!({"properties":{"api_key":{"writeOnly":true},"by_standard":{"additionalProperties":{"properties":{"api_key":{"writeOnly":true}}}}}});
        let old = json!({"api_key":"shared","by_standard":{"a":{"api_key":"own","base_url":"https://a.test"}}});
        for value in [Value::Null,json!("")] {
            let mut new = old.clone();
            new["api_key"] = Value::from(SECRET_PLACEHOLDER);
            new["by_standard"]["a"]["api_key"] = value;
            for rule in [Keep::Destination,Keep::Settings] {
                assert!(check_kept(rule,&schema,old.as_object().expect("old"),new.as_object().expect("new")).is_err());
            }
        }
    }

    #[test]
    fn saved_form_refusal_is_a_sentence() {
        assert_eq!(refusal("token","server").to_string(),"Enter token again because server changed.");
    }
}
