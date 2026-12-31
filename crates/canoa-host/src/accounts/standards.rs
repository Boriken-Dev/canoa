//! Apply coqui-acp's account standards to the settings a maker or a harness is given.

use std::collections::BTreeSet;

use coqui_acp_api::guatiao::{TryAsRef, Value};
use coqui_acp_api::{AccountKindInfo, AccountStandards, StandardSettings};

use crate::config::Settings;

/// Whether a setting's value selects the standards an account provides.
pub(crate) fn picks_by_value(info: &AccountKindInfo) -> bool {
    AccountStandards::new(info).by_value().is_some()
}

/// Whether accounts of this kind can override the address or credential key per standard.
pub(crate) fn names_per_standard(info: &AccountKindInfo) -> bool {
    AccountStandards::new(info).by_standard_key().is_some()
}

pub(crate) fn applied_as(
    info: &AccountKindInfo,
    settings: Option<&Settings>,
    standard: &str,
) -> StandardSettings {
    let map = settings.map(Settings::as_map);
    AccountStandards::new(info).applied_as(map, standard)
}

/// The key of the account's settings that holds its address for the model API: where `applied`'s address goes.
fn address_key(info: &AccountKindInfo) -> String {
    info.endpoints
        .iter()
        .find(|slot| slot.purpose == coqui_acp_api::MODEL_API)
        .and_then(|slot| slot.key.clone())
        .unwrap_or_else(|| crate::accounts::matching::BASE_URL.to_owned())
}

/// Whether the account's settings name an address for the model API other than the one its kind sends to when they name none.
pub(crate) fn moved(info: &AccountKindInfo, settings: Option<&Settings>) -> bool {
    let Some(named) = settings.and_then(|settings| settings.as_map().get(&address_key(info)))
    else {
        return false;
    };
    let own = info
        .endpoints
        .iter()
        .find(|slot| slot.purpose == coqui_acp_api::MODEL_API)
        .and_then(|slot| slot.default.as_deref());
    let named = TryAsRef::<str>::try_as_ref(named).filter(|named| !named.trim().is_empty());
    let Some(named) = named else {
        return false;
    };
    let Some(own) = own else {
        return true;
    };
    let read = |text: &str| url::Url::parse(text.trim().trim_end_matches('/')).ok();
    match (read(named), read(own)) {
        (Some(named), Some(own)) => named != own,
        _ => true,
    }
}

/// The standards the account provides, from its kind and its settings.
pub(crate) fn provided(info: &AccountKindInfo, settings: Option<&Settings>) -> Vec<String> {
    let map = settings.map(Settings::as_map);
    AccountStandards::new(info).provided(map)
}

/// `info` as it is for the account with `settings`: the same kind, providing what the account provides.
pub(crate) fn of_account(info: AccountKindInfo, settings: Option<&Settings>) -> AccountKindInfo {
    let provides = provided(&info, settings);
    info.provides(provides)
}

/// The settings the account's maker is given: the account's own, without the property that holds the standards (the grant carries
/// them as what it provides).
pub(crate) fn for_maker(info: &AccountKindInfo, settings: Option<&Settings>) -> Value {
    let Some(settings) = settings else {
        return Value::from(coqui_acp_api::guatiao::Map::new());
    };
    let mut map = settings.as_map().clone();
    if let Some(key) = AccountStandards::new(info).list_key() {
        map.remove(key);
    }
    Value::from(map)
}

/// The settings a harness is given for the account: without the properties that hold the standards and what each says, and with the
/// address `applied` names, in place of the account's own, when it names one. A harness that applies the account as one of a
/// standard (`borrowed`) is not given the setting whose value picked the standards either: it is the kind's own.
pub(crate) fn for_harness(
    info: &AccountKindInfo,
    settings: Option<&Settings>,
    applied: &StandardSettings,
    borrowed: bool,
) -> Value {
    let Some(settings) = settings else {
        return Value::from(coqui_acp_api::guatiao::Map::new());
    };
    let mut map = settings.as_map().clone();
    let standards = AccountStandards::new(info);
    for key in [standards.list_key(), standards.by_standard_key()]
        .into_iter()
        .flatten()
    {
        map.remove(key);
    }
    if borrowed && let Some((key, _)) = standards.by_value() {
        map.remove(key);
    }
    if borrowed && !moved(info, Some(settings)) {
        map.remove(&address_key(info));
    }
    if let Some(address) = &applied.base_url {
        map.set(&address_key(info), address.as_str());
    }
    Value::from(map)
}

/// The keys of `credentials` a harness is given for an account applied as one of `provides`, when `borrowed` and the account holds
/// keys no standard it provides names: those the well-known standards name. `None` when the harness is given them all: the account
/// is one of the harness's own kinds, a standard it provides is not a well-known one (its keys are unknown), or it holds nothing
/// more than the standards name.
pub(crate) fn keys_for(
    provides: &[String],
    borrowed: bool,
    credentials: &coqui_acp_api::Credentials,
) -> Option<BTreeSet<String>> {
    if !borrowed {
        return None;
    }
    let mut named = BTreeSet::new();
    for standard in provides {
        let known = coqui_acp_api::standard::well_known(standard)?;
        named.extend(known.credentials.iter().map(|key| (*key).to_owned()));
    }
    let held: BTreeSet<String> = credentials.keys().cloned().collect();
    let kept: BTreeSet<String> = held.intersection(&named).cloned().collect();
    (!kept.is_empty() && kept != held).then_some(kept)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn kind() -> AccountKindInfo {
        let mut kind = AccountKindInfo::new("gateway", "Gateway").provides(["openai-api"]);
        kind.settings = guatiao_serde::from_serde(json!({
            "type": "object",
            "properties": {
                "base_url": {"type": "string"},
                "standards": {"type": "array", "items": {"type": "string"}, "x-provides": true},
            },
        }))
        .expect("a schema");
        kind
    }

    fn settings(value: serde_json::Value) -> Settings {
        Settings::literal(value.as_object().cloned().expect("a table"))
    }

    #[test]
    fn a_harness_is_told_an_address_only_when_it_is_not_the_kind_s_own() {
        let mut info = kind();
        info.endpoints = vec![
            coqui_acp_api::EndpointSlot::new(coqui_acp_api::MODEL_API)
                .key("base_url")
                .default_url("https://api.example/v1"),
        ];
        let told = |address: &str, borrowed: bool| {
            let own = settings(json!({ "base_url": address }));
            let given = for_harness(&info, Some(&own), &StandardSettings::default(), borrowed);
            let given: Option<&coqui_acp_api::guatiao::Map> = given.try_as_ref();
            given.is_some_and(|given| given.get("base_url").is_some())
        };
        assert!(!told("https://api.example/v1/", true));
        assert!(told("https://api.example/v2", true));
        assert!(
            told("https://api.example/v1", false),
            "its own kind reads it"
        );
    }

    #[test]
    fn the_standards_an_account_names_are_what_it_provides_and_the_harness_is_not_told_them() {
        let info = kind();
        assert_eq!(AccountStandards::new(&info).list_key(), Some("standards"));
        let one =
            settings(json!({"base_url": "https://g", "standards": ["a-api", "b-api", "a-api"]}));
        assert_eq!(provided(&info, Some(&one)), ["a-api", "b-api"]);
        assert_eq!(
            of_account(info.clone(), Some(&one)).provides,
            ["a-api", "b-api"]
        );
        let given = for_harness(&info, Some(&one), &StandardSettings::default(), false);
        let given =
            guatiao_serde::adapt::from_value::<serde_json::Map<String, serde_json::Value>>(&given)
                .expect("a table");
        assert_eq!(given.keys().collect::<Vec<_>>(), ["base_url"]);
    }

    #[test]
    fn a_harness_is_given_the_keys_its_standard_names_and_the_maker_the_rest() {
        let held = coqui_acp_api::Credentials::from_iter([
            ("api_key", "k"),
            ("refresh_token", "r"),
            ("client_id", "c"),
        ]);
        let both = ["openai-api".to_owned(), "anthropic-api".to_owned()];
        let kept = keys_for(&both, true, &held).expect("a refresh token is not the harness's");
        assert_eq!(kept.into_iter().collect::<Vec<_>>(), ["api_key"]);
        assert!(
            keys_for(&both, false, &held).is_none(),
            "a kind of its own harness is given all"
        );
        let only = coqui_acp_api::Credentials::from_iter([("api_key", "k")]);
        assert!(
            keys_for(&both, true, &only).is_none(),
            "nothing to leave out"
        );
        let own = ["a-standard-nobody-named".to_owned()];
        assert!(
            keys_for(&own, true, &held).is_none(),
            "its keys are not known"
        );
        let none = coqui_acp_api::Credentials::from_iter([("refresh_token", "r")]);
        assert!(
            keys_for(&both, true, &none).is_none(),
            "the harness says why it cannot"
        );
    }

    #[test]
    fn a_kind_without_the_property_provides_what_it_says_and_an_account_without_it_does_too() {
        let plain = AccountKindInfo::new("k", "K").provides(["x-api"]);
        let any = settings(json!({"standards": ["y-api"]}));
        assert_eq!(provided(&plain, Some(&any)), ["x-api"]);
        let info = kind();
        assert_eq!(provided(&info, None), ["openai-api"]);
        // A value that is not a list of ids provides nothing, never something else.
        let wrong = settings(json!({"standards": "openai-api"}));
        assert!(provided(&info, Some(&wrong)).is_empty());
        let bad = settings(json!({"standards": ["Not An Id", "ok-api"]}));
        assert_eq!(provided(&info, Some(&bad)), ["ok-api"]);
    }

    fn by_value_kind() -> AccountKindInfo {
        let mut kind = AccountKindInfo::new("key", "Key");
        kind.settings = guatiao_serde::from_serde(json!({
            "type": "object",
            "properties": {
                "variable": {
                    "type": "string",
                    "x-provides-by-value": {"A_KEY": ["a-api"], "AB_KEY": ["a-api", "b-api", "a-api", "Not An Id"]},
                },
            },
        }))
        .expect("a schema");
        kind
    }

    #[test]
    fn the_value_of_a_setting_picks_the_standards_an_account_provides_and_another_value_picks_the_kinds_own()
     {
        let info = by_value_kind();
        assert!(picks_by_value(&info));
        assert!(!picks_by_value(&kind()));
        let held = |variable: &str| settings(json!({ "variable": variable }));
        assert_eq!(provided(&info, Some(&held("A_KEY"))), ["a-api"]);
        assert_eq!(
            provided(&info, Some(&held("AB_KEY"))),
            ["a-api", "b-api"],
            "once each, and only ids"
        );
        assert!(provided(&info, Some(&held("OTHER_KEY"))).is_empty());
        assert!(provided(&info, None).is_empty());
        assert_eq!(
            of_account(info.clone(), Some(&held("A_KEY"))).provides,
            ["a-api"]
        );
        let own = by_value_kind().provides(["own-api"]);
        assert_eq!(provided(&own, Some(&held("OTHER_KEY"))), ["own-api"]);
        assert_eq!(provided(&own, Some(&held("A_KEY"))), ["a-api"]);
    }

    #[test]
    fn a_harness_that_applies_the_account_as_a_standard_is_not_given_the_setting_that_picked_it() {
        let info = by_value_kind();
        let account = settings(json!({"variable": "A_KEY"}));
        let given = |borrowed: bool| {
            guatiao_serde::adapt::from_value::<serde_json::Value>(&for_harness(
                &info,
                Some(&account),
                &StandardSettings::default(),
                borrowed,
            ))
            .expect("JSON")
        };
        assert_eq!(
            given(false),
            json!({"variable": "A_KEY"}),
            "the kind's own harness"
        );
        assert_eq!(given(true), json!({}));
    }

    fn by_standard_kind() -> AccountKindInfo {
        let mut kind = kind();
        kind.settings = guatiao_serde::from_serde(json!({
            "type": "object",
            "properties": {
                "base_url": {"type": "string"},
                "standards": {"type": "array", "items": {"type": "string"}, "x-provides": true},
                "by_standard": {"type": "object", "x-by-standard": true},
            },
        }))
        .expect("a schema");
        kind.endpoints =
            vec![coqui_acp_api::EndpointSlot::new(coqui_acp_api::MODEL_API).key("base_url")];
        kind
    }

    #[test]
    fn an_account_names_the_address_and_the_key_form_for_each_standard_and_a_harness_is_given_the_one_it_applies()
     {
        let info = by_standard_kind();
        let account = settings(json!({
            "base_url": "https://g/default",
            "standards": ["a-api", "b-api", "c-api"],
            "by_standard": {
                "a-api": {"base_url": "https://g/v1"},
                "b-api": {"credential": "auth_token", "base_url": ""},
            },
        }));
        let first = applied_as(&info, Some(&account), "a-api");
        assert_eq!(first.base_url.as_deref(), Some("https://g/v1"));
        assert_eq!(first.credential, None);
        let second = applied_as(&info, Some(&account), "b-api");
        assert_eq!(second.base_url, None, "an empty address names none");
        assert_eq!(second.credential.as_deref(), Some("auth_token"));
        assert_eq!(
            applied_as(&info, Some(&account), "c-api"),
            StandardSettings::default()
        );
        // A kind with no such property says nothing, whatever the account holds.
        assert_eq!(
            applied_as(&kind(), Some(&account), "a-api"),
            StandardSettings::default()
        );
        let given = |applied: &StandardSettings| {
            guatiao_serde::adapt::from_value::<serde_json::Value>(&for_harness(
                &info,
                Some(&account),
                applied,
                false,
            ))
            .expect("JSON")
        };
        assert_eq!(
            given(&applied_as(&info, Some(&account), "a-api")),
            json!({"base_url": "https://g/v1"})
        );
        assert_eq!(
            given(&applied_as(&info, Some(&account), "c-api")),
            json!({"base_url": "https://g/default"}),
            "its own address where it names none"
        );
    }
}
