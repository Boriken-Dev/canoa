//! What the person is told of the addresses canoa.cfg names, as the policy in force judges them: by the shipped policy each one that is
//! plain http beyond this computer. The notes are where the person looks (`canoa check`, `canoa accounts list`, the log when the host
//! starts, and the application's account rows); an address a rule refuses stops the account or service it belongs to where that is
//! used (`accounts::check_settings`).

use crate::accounts::{self, matching::Catalogs};
use crate::config::Config;

/// The notes for every address `config` names, each in words that start with what names it (`account work: base_url`).
pub(crate) fn warnings(config: &Config) -> Vec<String> {
    let catalogs = Catalogs::new(config);
    let mut notes = Vec::new();
    for (name, account) in &config.accounts {
        if let Some(info) = catalogs.kind(account) {
            notes.extend(accounts::address_notes(
                name,
                &info,
                account.settings.as_ref(),
                &config.policy,
            ));
        }
    }
    notes.extend(service_and_sdk_warnings(config));
    notes.extend(crate::source_settings::notes(config));
    // A rule of the person's own that an install's or a system's limit holds the key of.
    notes.extend(config.policy.ignored().iter().cloned());
    notes
}

/// The notes for the addresses of the session services' tables and the `[sdk]` providers, which need no account catalog.
pub(crate) fn service_and_sdk_warnings(config: &Config) -> Vec<String> {
    let mut notes = Vec::new();
    for (service, text) in &config.services {
        if let Ok(table) = serde_json::from_str::<serde_json::Value>(text) {
            plain_http_in(
                &config.policy,
                &format!("host.services.{service}"),
                &table,
                &mut notes,
            );
        }
    }
    for (name, table) in &config.assist.sdk {
        if let Some(address) = &table.address {
            notes.extend(said(
                &config.policy,
                &format!("[sdk.{name}] address"),
                address,
            ));
        }
    }
    notes
}

/// What `policy` says of `address`, in the words of each verdict.
fn said(policy: &canoa::policy::Policy, what: &str, address: &str) -> Vec<String> {
    policy
        .judge_plain_http(what, address)
        .iter()
        .filter_map(|verdict| verdict.text().map(str::to_owned))
        .collect()
}

/// Notes each text value of `value`, at any depth, that is a plain http address, under the name of the table that holds it.
fn plain_http_in(
    policy: &canoa::policy::Policy,
    path: &str,
    value: &serde_json::Value,
    notes: &mut Vec<String>,
) {
    let Some(table) = value.as_object() else {
        return;
    };
    for (key, value) in table {
        match value {
            serde_json::Value::String(address)
                if address
                    .trim_start()
                    .to_ascii_lowercase()
                    .starts_with("http://") =>
            {
                notes.extend(said(policy, &format!("[{path}] {key}"), address));
            }
            serde_json::Value::Object(_) => {
                plain_http_in(policy, &format!("{path}.{key}"), value, notes);
            }
            _ => {}
        }
    }
}

/// Logs each note at `info` as a non-default setting.
pub(crate) fn log(config: &Config) {
    for note in warnings(config) {
        tracing::info!("non-default: {note}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config_of(text: &str) -> Config {
        Config::from_str_in(text, &crate::test_isolation::temp_dir()).expect("canoa.cfg parses")
    }

    #[test]
    fn plain_http_beyond_this_computer_is_noted_in_a_services_table_and_an_sdk_address_and_nowhere_else()
     {
        let quiet = config_of(
            "[host.services.mail.accounts.a]\nbackend = \"ews\"\nserver = \"https://mail.example/EWS/Exchange.asmx\"\nuser = \"u\"\npassword_env = \"P\"\n\
             [host.services.mail.accounts.b]\nbackend = \"graph\"\nclient_id = \"c\"\nserver = \"http://127.0.0.1:9/v1.0\"\n\
             [sdk.local]\nprovider = \"server\"\naddress = \"http://localhost:60570\"\n",
        );
        assert!(warnings(&quiet).is_empty(), "{:?}", warnings(&quiet));
        let loud = config_of(
            "[host.services.mail.accounts.a]\nbackend = \"ews\"\nserver = \"http://192.0.2.9/EWS/Exchange.asmx\"\nuser = \"u\"\npassword_env = \"P\"\n\
             [sdk.remote]\nprovider = \"server\"\naddress = \"http://192.0.2.9:60570\"\n",
        );
        let notes = warnings(&loud);
        assert_eq!(notes.len(), 2, "{notes:?}");
        assert!(
            notes[0]
                .starts_with("[host.services.mail.accounts.a] server is plain http to 192.0.2.9"),
            "{notes:?}"
        );
        assert!(
            notes[1].starts_with("[sdk.remote] address is plain http to 192.0.2.9"),
            "{notes:?}"
        );
        assert!(
            notes
                .iter()
                .all(|note| note.contains("policy default, rule network.plain_http")),
            "a note says which rule it is: {notes:?}"
        );
    }

    #[test]
    fn a_policy_that_expects_nothing_of_plain_http_says_nothing_of_it() {
        let text = "[sdk.remote]\nprovider = \"server\"\naddress = \"http://192.0.2.9:60570\"\n";
        assert_eq!(warnings(&config_of(text)).len(), 1);
        let mine = format!("{text}[policies.default.\"network.plain_http\"]\nexpect = \"any\"\n");
        assert!(warnings(&config_of(&mine)).is_empty());
    }
}
