//! Every text a person reads in the descriptions the methods of `words::DESCRIBED` answer only on a host that is set up (accounts,
//! notifiers, history stores, routes), read from the providers that describe them, has a Spanish word.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "tests name what they use from std"
)]

use std::collections::{BTreeMap, BTreeSet};

use canoa::history_store::{HistoryStore, StoreInfo};
use canoa::notifier::Notifier;
use canoa::telemetry::TelemetryExporter;
use coqui_acp_api::guatiao::Value as Described;
use coqui_acp_api::{AccountOffer, AccountProvider};
use serde_json::json;

use super::all;
use crate::forms::json_of;

/// Product names that read the same in every language.
const NAMES: &[&str] = &[
    "SQLite",
    "Foundry Local",
    "Phone (ntfy)",
    "Microsoft",
    "Windows",
    "Mail",
];

fn part(value: &Option<Described>) -> serde_json::Value {
    value
        .as_ref()
        .and_then(|value| json_of(value).ok())
        .unwrap_or(serde_json::Value::Null)
}

fn store(info: &StoreInfo) -> BTreeSet<String> {
    let mut shown = canoa::texts::shown(&json!({
        "title": info.title, "summary": info.summary, "location": info.location,
        "schema": part(&info.schema), "form": part(&info.form),
    }));
    shown.remove("");
    shown
}

fn offer(offer: &AccountOffer) -> BTreeSet<String> {
    let described = |value: &Described| json_of(value).unwrap_or(serde_json::Value::Null);
    let mut shown = BTreeSet::new();
    for kind in &offer.kinds {
        shown.extend(canoa::texts::shown(&json!({
            "title": kind.title, "description": kind.description, "notices": kind.notices,
            "schema": described(&kind.settings),
        })));
    }
    for method in &offer.logins {
        shown.extend(canoa::texts::shown(&json!({
            "title": method.title, "description": method.description, "steps": method.steps,
            "schema": described(&method.inputs),
        })));
    }
    shown
}

fn sources() -> BTreeMap<&'static str, BTreeSet<String>> {
    let mut found = BTreeMap::new();
    let mut put = |name, shown: BTreeSet<String>| {
        found.insert(name, shown);
    };
    put(
        "jsonl",
        store(
            &canoa::history_store::jsonl::JsonlStore
                .describe()
                .expect("described"),
        ),
    );
    put(
        "files",
        store(
            &canoa::history_store::files::FilesStore
                .describe()
                .expect("described"),
        ),
    );
    put(
        "sqlite",
        store(&canoa_sqlite::SqliteStore.describe().expect("described")),
    );
    put("api gateway", {
        let mut shown = offer(&canoa::api_gateway::offer());
        let info = canoa::api_gateway::ApiGatewayAccounts
            .describe()
            .expect("described");
        shown.extend([info.title, info.description]);
        shown
    });
    put("foundry", {
        let mut shown = offer(&canoa_foundry::account::offer());
        let info = canoa_foundry::FoundryAccounts
            .describe()
            .expect("described");
        shown.extend([info.title, info.description]);
        shown
    });
    put("files exporter", {
        use crate::telemetry::file::{FileExporter, FileSettings};
        use coqui_acp_api::guatiao::Schema as _;
        let info = FileExporter::from(FileSettings::default())
            .describe()
            .expect("described");
        let schema = FileSettings::schema().expect("a schema");
        canoa::texts::of_description(&info.title, info.help.as_deref(), Some(&schema), None)
    });
    put("desktop notifier", {
        let info = crate::notify::desktop::Desktop
            .describe()
            .expect("described");
        canoa::texts::of_description(
            &info.title,
            info.help.as_deref(),
            info.schema.as_ref(),
            info.form.as_ref(),
        )
    });
    put("mail notifier", {
        let info = canoa_mail::MailNotifier.describe().expect("described");
        canoa::texts::of_description(
            &info.title,
            info.help.as_deref(),
            info.schema.as_ref(),
            info.form.as_ref(),
        )
    });
    put("foundry model settings", {
        use canoa::store::models::ModelStore as _;
        let info = canoa_foundry::FoundryModels::default()
            .describe()
            .expect("described");
        let settings = info.settings.expect("settings");
        canoa::texts::of_description(
            "",
            settings.help.as_deref(),
            Some(&settings.schema),
            settings.form.as_ref(),
        )
        .into_iter()
        .filter(|text| !text.is_empty())
        .collect()
    });
    put("routes", crate::network::routes::shown_texts());
    put("secret providers", crate::secrets::builtin::shown_texts());
    found
}

#[test]
fn spanish_says_every_text_of_the_providers_a_set_up_host_describes() {
    let table = all().get("es").expect("a Spanish table");
    let mut missing: BTreeMap<String, &str> = BTreeMap::new();
    for (name, shown) in sources() {
        for text in shown {
            if !table.contains_key(&text)
                && !canoa::texts::is_literal(&text)
                && !NAMES.contains(&text.as_str())
            {
                missing.insert(text, name);
            }
        }
    }
    let lines: Vec<String> = missing
        .iter()
        .map(|(text, name)| format!("{text:?} <- {name}"))
        .collect();
    assert!(
        lines.is_empty(),
        "{} texts have no Spanish word:\n{}",
        lines.len(),
        lines.join("\n")
    );
}
