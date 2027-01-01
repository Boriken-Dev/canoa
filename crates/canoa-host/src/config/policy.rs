//! `policy` and `[policies.NAME]` of canoa.cfg's layers: read on their own, each layer apart, since an install's or a system's
//! rules are limits the person's own sit under and not values to merge.

use alloc::string::String;

use canoa::policy::{Layer, Role};
use guatiao::{Map, TryAsMut, TryAsRef, Value};

use super::ConfigError;

/// The two keys of one layer's document that belong to the policy, taken out of it before the layers merge.
pub(super) struct PolicyLayer {
    label: String,
    own: bool,
    policy: Option<String>,
    policies: Map,
}

impl PolicyLayer {
    /// What `document` holds of `policy` and `policies`, `document` left whole; `own` says the layer is the person's.
    pub(super) fn of(document: &Value, label: String, own: bool) -> Self {
        let table = TryAsRef::<Map>::try_as_ref(document);
        let policy = table
            .and_then(|table| table.get("policy"))
            .and_then(|value| TryAsRef::<str>::try_as_ref(value))
            .map(str::to_owned);
        let policies = table
            .and_then(|table| table.get("policies"))
            .and_then(|value| TryAsRef::<Map>::try_as_ref(value))
            .cloned()
            .unwrap_or_default();
        Self {
            label,
            own,
            policy,
            policies,
        }
    }

    /// Takes `policy` and `policies` out of `document`; `own` says the layer is the person's (or an extension's defaults below it).
    pub(super) fn take(document: &mut Value, label: String, own: bool) -> Self {
        let (policy, policies) = match TryAsMut::<Map>::try_as_mut(document) {
            Some(table) => {
                let policy = table
                    .remove("policy")
                    .and_then(|value| TryAsRef::<str>::try_as_ref(&value).map(str::to_owned));
                let policies = table
                    .remove("policies")
                    .and_then(|value| Map::try_from(value).ok())
                    .unwrap_or_default();
                (policy, policies)
            }
            None => (None, Map::new()),
        };
        Self {
            label,
            own,
            policy,
            policies,
        }
    }

    pub(super) fn layer(&self) -> Layer<'_> {
        Layer {
            label: &self.label,
            role: if self.own { Role::Own } else { Role::Limit },
            policy: self.policy.as_deref(),
            policies: Some(&self.policies),
        }
    }
}

/// The policy in force for `layers`, lowest first; a refusal of the configuration when a `[policies]` table cannot be used.
pub(super) fn policy_of(layers: &[PolicyLayer]) -> Result<canoa::policy::Policy, ConfigError> {
    let layers: alloc::vec::Vec<Layer<'_>> = layers.iter().map(PolicyLayer::layer).collect();
    canoa::policy::from_layers(&layers).map_err(|what| ConfigError::Invalid { entry: None, what })
}

#[cfg(test)]
mod tests {
    use super::super::{Config, Layers};
    use canoa::policy::{Fact, Verdict};
    use std::path::{Path, PathBuf};

    const ANY: &str = "expect = \"any\"\n";

    fn config_of(text: &str) -> Config {
        Config::from_str_in(text, &crate::test_isolation::temp_dir()).expect("canoa.cfg parses")
    }

    fn scratch(name: &str) -> PathBuf {
        let dir = crate::test_isolation::temp_dir()
            .join(format!("canoa-policy-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("directory");
        dir
    }

    fn write(dir: &Path, name: &str, text: &str) -> PathBuf {
        let file = dir.join(name);
        std::fs::write(&file, text).expect("write");
        file
    }

    #[test]
    fn a_file_with_no_policy_has_the_shipped_one_in_force() {
        let config = config_of("");
        assert_eq!(config.policy.name(), "default");
        assert_eq!(*config.policy, canoa::policy::Policy::shipped());
    }

    #[test]
    fn a_policy_the_person_names_in_their_file_is_in_force() {
        let config = config_of(&format!(
            "policy = \"mine\"\n[policies.mine.\"address.login\"]\n{ANY}"
        ));
        assert_eq!(config.policy.name(), "mine");
        assert_eq!(
            config.policy.judge(Fact::AddressLogin, true, "x"),
            Verdict::Met
        );
        // What it leaves out is the shipped policy's.
        assert!(
            config
                .policy
                .judge(Fact::DownloadChecked, false, "x")
                .is_refused()
        );
    }

    #[test]
    fn a_policy_that_is_named_and_not_written_or_names_no_setting_refuses_the_configuration() {
        let missing =
            Config::from_str_in("policy = \"strict\"\n", &crate::test_isolation::temp_dir())
                .expect_err("not written")
                .to_string();
        assert!(missing.contains("strict"), "{missing}");
        let unknown = Config::from_str_in(
            &format!("[policies.default.\"network.nothing\"]\n{ANY}"),
            &crate::test_isolation::temp_dir(),
        )
        .expect_err("no such setting")
        .to_string();
        assert!(unknown.contains("network.nothing"), "{unknown}");
    }

    #[test]
    fn the_layers_below_the_persons_file_are_limits_it_sits_under() {
        let dir = scratch("layers");
        let system = write(
            &dir,
            "system.cfg",
            "[policies.default.\"network.plain_http\"]\nexpect = \"equal\"\nvalue = \"false\"\non_unmet = \"refuse\"\n",
        );
        let own = write(
            &dir,
            "own.cfg",
            &format!(
                "policy = \"mine\"\n[policies.mine.\"network.plain_http\"]\n{ANY}[policies.mine.\"address.login\"]\n{ANY}"
            ),
        );
        let config =
            Config::load_layers(&Layers::from_files(vec![system, own])).expect("both layers");
        // The system's rule holds against the person's for the same key, and the person's own for another key is theirs.
        assert!(config.policy.judge(Fact::PlainHttp, true, "x").is_refused());
        assert_eq!(
            config.policy.judge(Fact::AddressLogin, true, "x"),
            Verdict::Met
        );
        assert_eq!(
            config.policy.ignored().len(),
            1,
            "{:?}",
            config.policy.ignored()
        );
        assert!(config.policy.ignored()[0].contains("network.plain_http"));
        std::fs::remove_dir_all(dir).expect("cleanup");
    }

    #[test]
    fn the_policy_of_a_command_that_reads_no_configuration_is_the_layers_alone() {
        let dir = scratch("alone");
        let own = write(
            &dir,
            "own.cfg",
            &format!("[policies.default.\"network.plain_websocket\"]\n{ANY}"),
        );
        let policy = Config::policy_of_layers(&Layers::only(own)).expect("policy");
        assert_eq!(policy.judge(Fact::PlainWebsocket, true, "x"), Verdict::Met);
        std::fs::remove_dir_all(dir).expect("cleanup");
    }

    #[test]
    fn every_key_of_the_shipped_policy_is_documented_with_the_rule_it_ships() {
        let docs = std::fs::read_to_string(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../docs/configuration.md"
        ))
        .expect("docs/configuration.md");
        for fact in Fact::ALL {
            assert!(
                docs.contains(&format!("[policies.default.\"{}\"]", fact.key())),
                "{fact}"
            );
        }
    }
}
