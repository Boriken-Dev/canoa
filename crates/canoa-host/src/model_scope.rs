//! Keeps the model a session offers, and the model a client sets, within what the account the connection runs on lists.
//!
//! A harness advertises the models it knows by its own names (aliases such as `sonnet`). An account of another provider routes
//! only the ids its catalog lists, so a session that offered the harness's names would let a person pick one the account cannot
//! reach. This layer filters the model choices of the session's `configOptions` (in a session's answer and in an update) down to the
//! catalog's ids, leaving each choice's label as the agent worded it, and answers a request that sets a model outside the catalog
//! with a refusal before any prompt is sent.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "a channel's timeout is a std duration"
)]

use core::time::Duration;
use std::collections::BTreeSet;
use std::sync::{Mutex, OnceLock, PoisonError};

use coqui_transport::{Channel, Failure};
use serde::{Deserialize, Serialize};

/// JSON-RPC's "invalid params".
const INVALID_PARAMS: i64 = -32602;

/// What an account's catalog lets a session use.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Catalog {
    /// The ids the account routes, in the catalog's order.
    ids: Vec<String>,
    /// How the account is named in a refusal.
    who: String,
}

impl Catalog {
    /// The models `listing` offers for chat, as `who` is named in a refusal. A listing the provider could not give, or that lists
    /// no model, scopes nothing: the session's own options decide, as they do where an account cannot list its models.
    pub(crate) fn of(who: String, listing: &crate::options::Choices) -> Option<Self> {
        if !listing.known {
            return None;
        }
        let ids: Vec<String> = listing
            .models
            .iter()
            .filter(|model| {
                model.capabilities.is_empty()
                    || model.capabilities.iter().any(|each| each == "chat")
            })
            .map(|model| model.id.clone())
            .collect();
        (!ids.is_empty()).then_some(Self { ids, who })
    }

    fn lists(&self, id: &str) -> bool {
        self.ids.iter().any(|each| each == id)
    }

    fn refusal(&self, model: &str) -> String {
        format!(
            "model {model:?} is not one {} lists (it lists: {})",
            self.who,
            self.ids.join(", ")
        )
    }
}

/// Whether the account `settings` sets the address of the model API its kind `info` names: it is then pointed at a service of its
/// own (a gateway or a proxy), whose catalog is the only list of what it routes. An account at its vendor's own address takes the
/// harness's own names.
pub(crate) fn names_an_address(
    info: &coqui_acp_api::AccountKindInfo,
    settings: &coqui_acp_api::guatiao::Value,
) -> bool {
    use coqui_acp_api::guatiao::{Map, TryAsRef};
    let Some(map) = TryAsRef::<Map>::try_as_ref(settings) else {
        return false;
    };
    info.endpoints
        .iter()
        .filter(|slot| slot.purpose == coqui_acp_api::MODEL_API)
        .filter_map(|slot| slot.key.as_deref())
        .any(|key| {
            map.get(key)
                .and_then(TryAsRef::<str>::try_as_ref)
                .is_some_and(|address| !address.is_empty())
        })
}

/// The fields of a message that are not read here, kept as they came.
type Rest = serde_json::Map<String, serde_json::Value>;

/// One choice of a select option: a value, or a group of choices.
#[derive(Deserialize, Serialize)]
#[serde(untagged)]
enum Choice {
    Group {
        options: Vec<Choice>,
        #[serde(flatten)]
        rest: Rest,
    },
    Value {
        value: String,
        #[serde(flatten)]
        rest: Rest,
    },
}

/// One option of a session's `configOptions`: its id, its category and, for a select, its choices.
#[derive(Deserialize, Serialize)]
struct ConfigOption {
    id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    category: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    options: Option<Vec<Choice>>,
    #[serde(flatten)]
    rest: Rest,
}

/// The part of a message that holds a session's options: an answer's `result` or an update's `params.update`.
#[derive(Deserialize, Serialize)]
struct Options {
    #[serde(
        default,
        rename = "configOptions",
        skip_serializing_if = "Option::is_none"
    )]
    config_options: Option<Vec<ConfigOption>>,
    #[serde(flatten)]
    rest: Rest,
}

#[derive(Deserialize, Serialize)]
struct Params {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    update: Option<Options>,
    #[serde(flatten)]
    rest: Rest,
}

/// An agent's message, as far as its options are read.
#[derive(Deserialize, Serialize)]
struct FromAgent {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    result: Option<Options>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    params: Option<Params>,
    #[serde(flatten)]
    rest: Rest,
}

/// A JSON-RPC request id: a number or a string.
#[derive(Deserialize, Serialize)]
#[serde(untagged)]
enum RequestId {
    Number(i64),
    Text(String),
}

/// A value a request sets: text, or anything else, which is no model.
#[derive(Deserialize)]
#[serde(untagged)]
enum Setting {
    Text(String),
    Other(serde::de::IgnoredAny),
}

/// What a client's request sets of a session.
#[derive(Deserialize, Default)]
struct Sets {
    #[serde(default, rename = "configId")]
    config_id: Option<String>,
    #[serde(default)]
    value: Option<Setting>,
    #[serde(default, rename = "modelId")]
    model_id: Option<String>,
}

#[derive(Deserialize)]
struct Request {
    method: String,
    id: Option<RequestId>,
    #[serde(default)]
    params: Sets,
}

/// The answer that refuses a request.
#[derive(Serialize)]
struct Refusal<'a> {
    jsonrpc: &'static str,
    id: &'a RequestId,
    error: RefusalError,
}

#[derive(Serialize)]
struct RefusalError {
    code: i64,
    message: String,
}

/// A channel that keeps the model choices of a session within an account's catalog and refuses a model outside it.
///
/// The catalog is asked for the first time a model choice passes: a connection that never shows one asks nothing.
pub(crate) struct ModelScope<'a, C: Channel + ?Sized> {
    inner: &'a C,
    catalog: &'a (dyn Fn() -> Option<Catalog> + Send + Sync),
    asked: OnceLock<Option<Catalog>>,
    /// The ids of the options the agent offered as the model, by which a request that sets one is recognised.
    options: Mutex<BTreeSet<String>>,
}

impl<'a, C: Channel + ?Sized> ModelScope<'a, C> {
    /// `inner`, with the models of its sessions kept to what `catalog` returns when first asked.
    pub(crate) fn new(
        inner: &'a C,
        catalog: &'a (dyn Fn() -> Option<Catalog> + Send + Sync),
    ) -> Self {
        Self {
            inner,
            catalog,
            asked: OnceLock::new(),
            options: Mutex::new(BTreeSet::new()),
        }
    }

    fn catalog(&self) -> Option<&Catalog> {
        self.asked.get_or_init(|| (self.catalog)()).as_ref()
    }

    /// `message` with the model choices of every `configOptions` list in it kept to the catalog; `None` when nothing changed.
    fn scoped(&self, message: &[u8]) -> Option<Vec<u8>> {
        if !contains(message, b"configOptions") {
            return None;
        }
        let mut sent = serde_json::from_slice::<FromAgent>(message).ok()?;
        let catalog = self.catalog()?;
        let lists = sent
            .result
            .as_mut()
            .and_then(|options| options.config_options.as_mut())
            .into_iter()
            .chain(
                sent.params
                    .as_mut()
                    .and_then(|params| params.update.as_mut())
                    .and_then(|options| options.config_options.as_mut()),
            );
        let mut changed = false;
        for option in lists.flatten() {
            if option.category.as_deref() != Some("model") {
                continue;
            }
            self.options
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .insert(option.id.clone());
            if let Some(choices) = &mut option.options {
                changed |= keep_listed(choices, catalog);
            }
        }
        if changed {
            serde_json::to_vec(&sent).ok()
        } else {
            None
        }
    }

    /// The refusal of `message` when it sets a model the catalog does not list.
    fn refusal(&self, message: &[u8]) -> Option<Vec<u8>> {
        if !(contains(message, b"session/set_config_option")
            || contains(message, b"session/set_model"))
        {
            return None;
        }
        let request = serde_json::from_slice::<Request>(message).ok()?;
        let model = match request.method.as_str() {
            "session/set_model" => request.params.model_id?,
            "session/set_config_option" => {
                let id = request.params.config_id?;
                if !self
                    .options
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .contains(&id)
                {
                    return None;
                }
                match request.params.value? {
                    Setting::Text(model) => model,
                    Setting::Other(_) => return None,
                }
            }
            _ => return None,
        };
        let catalog = self.catalog()?;
        if catalog.lists(&model) {
            return None;
        }
        serde_json::to_vec(&Refusal {
            jsonrpc: "2.0",
            id: request.id.as_ref()?,
            error: RefusalError {
                code: INVALID_PARAMS,
                message: catalog.refusal(&model),
            },
        })
        .ok()
    }
}

fn contains(message: &[u8], needle: &[u8]) -> bool {
    message.windows(needle.len()).any(|each| each == needle)
}

/// Keeps only the choices of `choices` that `catalog` lists, by value; true when something was dropped. A group left with no
/// choice goes too.
fn keep_listed(choices: &mut Vec<Choice>, catalog: &Catalog) -> bool {
    let mut changed = false;
    for choice in choices.iter_mut() {
        if let Choice::Group { options, .. } = choice {
            changed |= keep_listed(options, catalog);
        }
    }
    let before = choices.len();
    choices.retain(|choice| match choice {
        Choice::Group { options, .. } => !options.is_empty(),
        Choice::Value { value, .. } => catalog.lists(value),
    });
    changed || before != choices.len()
}

impl<C: Channel + ?Sized> Channel for ModelScope<'_, C> {
    fn send(&self, message: &[u8]) -> Result<(), Failure> {
        match self.scoped(message) {
            Some(scoped) => self.inner.send(&scoped),
            None => self.inner.send(message),
        }
    }

    /// A refused request reads as a timeout, after which the channel is still usable.
    fn receive(&self, timeout: Option<Duration>) -> Result<Option<Vec<u8>>, Failure> {
        let received = self.inner.receive(timeout)?;
        if let Some(message) = &received
            && let Some(refusal) = self.refusal(message)
        {
            self.inner.send(&refusal)?;
            return Err(Failure::Timeout);
        }
        Ok(received)
    }

    fn close(&self) {
        self.inner.close();
    }

    fn set_max_message(&self, bytes: usize) {
        self.inner.set_max_message(bytes);
    }
}

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;

    use serde_json::{Value, json};

    use super::*;

    /// A channel that hands out the client's requests it was given and keeps what is sent to the client.
    #[derive(Default)]
    struct Client {
        requests: Mutex<VecDeque<Vec<u8>>>,
        answered: Mutex<Vec<Value>>,
    }

    impl Channel for Client {
        // typed-boundary: free-form a test reads whatever the layer sent, by key
        fn send(&self, message: &[u8]) -> Result<(), Failure> {
            self.answered
                .lock()
                .expect("a lock")
                .push(serde_json::from_slice(message).expect("JSON"));
            Ok(())
        }
        fn receive(&self, _: Option<Duration>) -> Result<Option<Vec<u8>>, Failure> {
            Ok(self.requests.lock().expect("a lock").pop_front())
        }
        fn close(&self) {}
        fn set_max_message(&self, _: usize) {}
    }

    fn catalog() -> Option<Catalog> {
        Some(Catalog {
            ids: vec!["acme/large".to_owned(), "acme/small".to_owned()],
            who: "account \"work\"".to_owned(),
        })
    }

    fn bytes(value: &Value) -> Vec<u8> {
        serde_json::to_vec(value).expect("JSON")
    }

    fn offered() -> Value {
        json!({"jsonrpc": "2.0", "id": 1, "result": {"sessionId": "s", "configOptions": [
            {"id": "model", "name": "Model", "category": "model", "type": "select", "currentValue": "sonnet",
             "options": [
                {"value": "sonnet", "name": "Sonnet"},
                {"value": "acme/large", "name": "sonnet"},
                {"value": "acme/small", "name": "Small"}]},
            {"id": "mode", "name": "Mode", "category": "mode", "type": "select", "currentValue": "default",
             "options": [{"value": "default", "name": "Default"}]}]}})
    }

    fn values(option: &Value) -> Vec<&str> {
        option["options"]
            .as_array()
            .expect("choices")
            .iter()
            .filter_map(|each| each["value"].as_str())
            .collect()
    }

    fn set(id: i64, config: &str, value: &Value) -> Vec<u8> {
        bytes(
            &json!({"jsonrpc": "2.0", "id": id, "method": "session/set_config_option",
            "params": {"sessionId": "s", "configId": config, "value": value}}),
        )
    }

    #[test]
    fn the_model_choices_of_a_session_are_the_catalogs_ids_whatever_their_labels_say() {
        let client = Client::default();
        let scope = ModelScope::new(&client, &catalog);
        scope.send(&bytes(&offered())).expect("sent");
        let answered = client.answered.lock().expect("a lock");
        let options = &answered[0]["result"]["configOptions"];
        assert_eq!(values(&options[0]), ["acme/large", "acme/small"]);
        assert_eq!(
            options[0]["options"][0]["name"], "sonnet",
            "a label is the agent's wording and is not the id"
        );
        assert_eq!(options[0]["currentValue"], "sonnet");
        assert_eq!(values(&options[1]), ["default"], "only the model is scoped");
        assert_eq!(answered[0]["result"]["sessionId"], "s");
    }

    #[test]
    fn an_update_of_the_options_is_scoped_the_same_way() {
        let client = Client::default();
        let scope = ModelScope::new(&client, &catalog);
        let update = json!({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": "s",
            "update": {"sessionUpdate": "config_option_update", "configOptions": offered()["result"]["configOptions"]}}});
        scope.send(&bytes(&update)).expect("sent");
        let answered = client.answered.lock().expect("a lock");
        let options = &answered[0]["params"]["update"]["configOptions"];
        assert_eq!(values(&options[0]), ["acme/large", "acme/small"]);
        assert_eq!(
            answered[0]["params"]["update"]["sessionUpdate"],
            "config_option_update"
        );
    }

    #[test]
    fn a_group_of_choices_keeps_only_what_the_catalog_lists_and_goes_when_none_is() {
        let client = Client::default();
        let scope = ModelScope::new(&client, &catalog);
        let grouped = json!({"jsonrpc": "2.0", "id": 2, "result": {"configOptions": [
            {"id": "model", "category": "model", "options": [
                {"group": "A", "options": [{"value": "acme/large", "name": "Large"}, {"value": "sonnet", "name": "S"}]},
                {"group": "B", "options": [{"value": "opus", "name": "O"}]}]}]}});
        scope.send(&bytes(&grouped)).expect("sent");
        let answered = client.answered.lock().expect("a lock");
        let groups = answered[0]["result"]["configOptions"][0]["options"]
            .as_array()
            .expect("groups");
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0]["group"], "A");
        assert_eq!(values(&groups[0]), ["acme/large"]);
    }

    #[test]
    fn a_model_outside_the_catalog_is_refused_before_it_reaches_the_agent_and_a_listed_one_is_not()
    {
        let client = Client::default();
        let scope = ModelScope::new(&client, &catalog);
        scope.send(&bytes(&offered())).expect("sent");
        client.requests.lock().expect("a lock").extend([
            set(7, "model", &json!("sonnet")),
            set(8, "model", &json!("acme/small")),
        ]);
        assert!(matches!(scope.receive(None), Err(Failure::Timeout)));
        let refusal = client
            .answered
            .lock()
            .expect("a lock")
            .pop()
            .expect("answered");
        assert_eq!(refusal["id"], 7);
        assert_eq!(refusal["error"]["code"], INVALID_PARAMS);
        let why = refusal["error"]["message"].as_str().expect("a reason");
        assert!(
            why.contains("\"sonnet\"") && why.contains("acme/large") && why.contains("\"work\""),
            "{why}"
        );
        let passed = scope.receive(None).expect("received").expect("a request");
        assert!(String::from_utf8_lossy(&passed).contains("acme/small"));
    }

    #[test]
    fn a_model_set_by_the_older_request_is_judged_too() {
        let client = Client::default();
        let scope = ModelScope::new(&client, &catalog);
        client
            .requests
            .lock()
            .expect("a lock")
            .push_back(bytes(&json!({"jsonrpc": "2.0", "id": 3,
            "method": "session/set_model", "params": {"sessionId": "s", "modelId": "sonnet"}})));
        assert!(matches!(scope.receive(None), Err(Failure::Timeout)));
        assert_eq!(client.answered.lock().expect("a lock")[0]["id"], 3);
    }

    #[test]
    fn an_option_that_is_not_the_model_is_never_judged_by_the_catalog() {
        let client = Client::default();
        let scope = ModelScope::new(&client, &catalog);
        scope.send(&bytes(&offered())).expect("sent");
        client.requests.lock().expect("a lock").extend([
            set(8, "mode", &json!("plan")),
            set(9, "model", &json!(true)),
        ]);
        assert!(scope.receive(None).expect("received").is_some());
        assert!(scope.receive(None).expect("received").is_some());
        assert_eq!(client.answered.lock().expect("a lock").len(), 1);
    }

    #[test]
    fn an_account_that_lists_nothing_scopes_nothing() {
        let client = Client::default();
        let none = || None;
        let scope = ModelScope::new(&client, &none);
        scope.send(&bytes(&offered())).expect("sent");
        let answered = client.answered.lock().expect("a lock");
        assert_eq!(values(&answered[0]["result"]["configOptions"][0]).len(), 3);
        client
            .requests
            .lock()
            .expect("a lock")
            .push_back(set(4, "model", &json!("anything")));
        assert!(scope.receive(None).expect("received").is_some());
    }
}
