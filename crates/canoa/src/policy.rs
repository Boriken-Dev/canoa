//! The policy: what the person (or an install, or a system) expects of the settings Canoa compares, as coqui-builder rules.
//!
//! A library states a setting's value as a fact (`address::holds_login`, a kubeconfig's `insecure-skip-tls-verify`); the application
//! compares it here and does what the rule says: report it, or refuse what it governs. Nothing in Canoa judges a value on its own.
//!
//! A [`Policy`] is a coqui-builder [`Profile`]: one [`Rule`] per key of [`Facts`] (and per setting of a source file, keyed
//! `source.SETTING`, which [`Policy::judge_source_setting`] compares), each an expectation and
//! what to do with a value outside it (`on_unmet`, `report` by default or `refuse`). The shipped policy ([`Policy::shipped`],
//! `default.toml`) is data: it keeps what Canoa did before policies existed, and a person copies it into canoa.cfg to change it.
//!
//! Where policies come from: [`from_layers`] lays the person's rules over the shipped ones and the rules of an install or a system
//! layer over the person's, key by key, so a limit set by an install or a system holds whatever the person's file says.

use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::fmt;
use std::sync::RwLock;

use coqui_builder::{
    Describe, Description, Expect, KeyPath, Partial, Profile, Report, Response, Rule,
};
use serde::Deserialize;

mod source;

pub use source::{SOURCE_PREFIX, SettingType, SettingValue, SourceSetting};

/// The name of the policy in force when canoa.cfg names none, and of the one that ships.
pub const DEFAULT: &str = "default";

/// The text of the shipped policy: a canoa.cfg fragment (`[policies.default."KEY"]`) a person reads and copies.
pub const SHIPPED_TEXT: &str = include_str!("policy/default.toml");

/// The settings a rule can name, by the keys of this struct, each a fact about what canoa.cfg or the machine holds. A key not here is
/// no setting, and a policy that names one is refused.
#[derive(Describe, Debug, Clone, PartialEq, Default)]
pub struct Facts {
    /// Addresses and listeners.
    #[map(default)]
    pub network: NetworkFacts,
    /// What an address is made of.
    #[map(default)]
    pub address: AddressFacts,
    /// A cluster the portal reaches through a kubeconfig.
    #[map(default)]
    pub kubernetes: KubernetesFacts,
    /// What the Store installs and downloads.
    #[map(default)]
    pub store: StoreFacts,
}

/// Addresses and listeners.
#[derive(Describe, Debug, Clone, PartialEq, Default)]
pub struct NetworkFacts {
    /// An address of an account, a session service, an SDK provider, the registry, the skills search or a client's MCP server is plain
    /// `http` to somewhere beyond this computer: what is sent there crosses the network unprotected.
    #[map(default)]
    pub plain_http: bool,
    /// A listener (a `[host.agents.NAME]`, `[host.providers.NAME]` or other entry's `listen`, the control channel, `pair --listen`)
    /// is a plain WebSocket on an address beyond this computer: any machine that reaches it may try the proof.
    #[map(default)]
    pub plain_websocket: bool,
}

/// What an address is made of.
#[derive(Describe, Debug, Clone, PartialEq, Default)]
pub struct AddressFacts {
    /// An account's address holds a login (`user:password@`), which ends up wherever the address is written down.
    #[map(default)]
    pub login: bool,
}

/// A cluster the portal reaches through a kubeconfig.
#[derive(Describe, Debug, Clone, PartialEq)]
pub struct KubernetesFacts {
    /// The cluster's server certificate is checked against its certificate authority; false when the kubeconfig says
    /// `insecure-skip-tls-verify: true`.
    #[map(default = true)]
    pub verify_server: bool,
    /// The cluster's API address is plain `http` to somewhere beyond this computer: the bearer token travels in the clear.
    #[map(default)]
    pub plain_http: bool,
}

impl Default for KubernetesFacts {
    fn default() -> Self {
        Self {
            verify_server: true,
            plain_http: false,
        }
    }
}

/// What the Store installs and downloads.
#[derive(Describe, Debug, Clone, PartialEq)]
pub struct StoreFacts {
    /// An install runs as an administrator or root, or its plan changes what only one can.
    #[map(default)]
    pub install_elevated: bool,
    /// A download has a digest to check it against; false for one nothing checks.
    #[map(default = true)]
    pub download_checked: bool,
}

impl Default for StoreFacts {
    fn default() -> Self {
        Self {
            install_elevated: false,
            download_checked: true,
        }
    }
}

/// One fact a call site holds and asks the policy about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Fact {
    /// `network.plain_http`.
    PlainHttp,
    /// `network.plain_websocket`.
    PlainWebsocket,
    /// `address.login`.
    AddressLogin,
    /// `kubernetes.verify_server`.
    KubernetesVerifyServer,
    /// `kubernetes.plain_http`.
    KubernetesPlainHttp,
    /// `store.install_elevated`.
    InstallElevated,
    /// `store.download_checked`.
    DownloadChecked,
}

impl Fact {
    /// Every fact.
    pub const ALL: [Fact; 7] = [
        Fact::PlainHttp,
        Fact::PlainWebsocket,
        Fact::AddressLogin,
        Fact::KubernetesVerifyServer,
        Fact::KubernetesPlainHttp,
        Fact::InstallElevated,
        Fact::DownloadChecked,
    ];

    /// The key a rule names it by.
    #[must_use]
    pub const fn key(self) -> &'static str {
        match self {
            Self::PlainHttp => "network.plain_http",
            Self::PlainWebsocket => "network.plain_websocket",
            Self::AddressLogin => "address.login",
            Self::KubernetesVerifyServer => "kubernetes.verify_server",
            Self::KubernetesPlainHttp => "kubernetes.plain_http",
            Self::InstallElevated => "store.install_elevated",
            Self::DownloadChecked => "store.download_checked",
        }
    }

    fn set(self, facts: &mut Facts, value: bool) {
        match self {
            Self::PlainHttp => facts.network.plain_http = value,
            Self::PlainWebsocket => facts.network.plain_websocket = value,
            Self::AddressLogin => facts.address.login = value,
            Self::KubernetesVerifyServer => facts.kubernetes.verify_server = value,
            Self::KubernetesPlainHttp => facts.kubernetes.plain_http = value,
            Self::InstallElevated => facts.store.install_elevated = value,
            Self::DownloadChecked => facts.store.download_checked = value,
        }
    }
}

/// What the policy says about a fact's value.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Verdict {
    /// The value meets the rule, or no rule names it.
    Met,
    /// The rule is unmet and asks to report: the line to show.
    Reported(String),
    /// The rule is unmet and asks to refuse: why what it governs does not go ahead.
    Refused(String),
}

impl Verdict {
    /// Whether what the rule governs is stopped.
    #[must_use]
    pub const fn is_refused(&self) -> bool {
        matches!(self, Self::Refused(_))
    }

    /// The line to show for a report, or the refusal.
    #[must_use]
    pub fn text(&self) -> Option<&str> {
        match self {
            Self::Met => None,
            Self::Reported(text) | Self::Refused(text) => Some(text),
        }
    }
}

/// The rules in force, and where they came from.
#[derive(Clone)]
pub struct Policy {
    name: String,
    profile: Profile,
    description: Arc<Description>,
    /// The person's rules that were not used, each with why.
    ignored: Vec<String>,
}

impl fmt::Debug for Policy {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Policy")
            .field("name", &self.name)
            .field("profile", &self.profile)
            .field("ignored", &self.ignored)
            .finish()
    }
}

impl PartialEq for Policy {
    fn eq(&self, other: &Self) -> bool {
        self.name == other.name && self.profile == other.profile && self.ignored == other.ignored
    }
}

impl Eq for Policy {}

impl Default for Policy {
    fn default() -> Self {
        Self::shipped()
    }
}

#[derive(Deserialize)]
struct Shipped {
    policies: BTreeMap<String, Partial<Profile>>,
}

fn description() -> Arc<Description> {
    static DESCRIPTION: std::sync::OnceLock<Arc<Description>> = std::sync::OnceLock::new();
    Arc::clone(DESCRIPTION.get_or_init(|| Arc::new(Facts::description())))
}

/// The rules of one `[policies.NAME]` table, which names no key of [`Facts`] or holds a rule it cannot read: refused with the reason.
fn profile_of(name: &str, table: &toml::Table) -> Result<Profile, String> {
    let partial: Partial<Profile> = toml::Value::Table(table.clone())
        .try_into()
        .map_err(|error: toml::de::Error| format!("policy {name}: {}", error.message()))?;
    let profile = partial
        .build()
        .map_err(|missing| format!("policy {name}: a rule lacks {missing:?}"))?;
    names_only_settings(&profile).map_err(|why| format!("policy {name}: {why}"))?;
    Ok(profile)
}

/// Whether every key of `profile` is a setting of [`Facts`] and every expectation is one its value can hold.
fn names_only_settings(profile: &Profile) -> Result<(), String> {
    profile.bind::<Facts>().map_err(|error| error.to_string())?;
    for (key, _) in profile.entries() {
        // A rule of a source file's setting names a place its file declares, which only the file knows.
        if source::is_source_key(key) {
            continue;
        }
        if !Fact::ALL.iter().any(|fact| fact.key() == key.to_string()) {
            return Err(format!("{key} is no setting a policy can name"));
        }
    }
    Ok(())
}

impl Policy {
    /// The policy that ships (`default.toml`): what Canoa did before policies existed.
    ///
    /// # Panics
    ///
    /// Never for the file that ships: a test holds it to parse and to name only keys of [`Facts`].
    #[must_use]
    pub fn shipped() -> Self {
        let shipped: Shipped = toml::from_str(SHIPPED_TEXT).expect("default.toml parses");
        let profile = shipped
            .policies
            .into_iter()
            .find(|(name, _)| name == DEFAULT)
            .and_then(|(_, partial)| partial.build().ok())
            .expect("default.toml holds [policies.default]");
        Self {
            name: DEFAULT.to_owned(),
            profile,
            description: description(),
            ignored: Vec::new(),
        }
    }

    /// This policy with no rule for `fact`: what a test or an embedding uses to let one through.
    #[must_use]
    pub fn without(mut self, fact: Fact) -> Self {
        if let Ok(key) = fact.key().parse::<KeyPath>() {
            self.profile.remove(&key);
        }
        self
    }

    /// This policy with `rule` for `fact`.
    #[must_use]
    pub fn with(mut self, fact: Fact, rule: impl Into<Rule>) -> Self {
        if let Ok(key) = fact.key().parse::<KeyPath>() {
            self.profile.insert(key, rule);
        }
        self
    }

    /// What the policy says of `address`, a setting `what` names (`account work: base_url`), where a login in an address is judged
    /// too: one verdict for each of its facts that is unmet, a login (`address.login`) and plain `http` beyond this computer
    /// (`network.plain_http`). Nothing for an address that is none, or that meets every rule.
    #[must_use]
    pub fn judge_address(&self, what: &str, address: &str) -> Vec<Verdict> {
        self.judge_address_for(what, address, true)
    }

    /// As [`judge_address`](Self::judge_address) for an address whose login Canoa has never judged (an MCP server a client names, a
    /// service's or an SDK provider's address): only `network.plain_http`.
    #[must_use]
    pub fn judge_plain_http(&self, what: &str, address: &str) -> Vec<Verdict> {
        self.judge_address_for(what, address, false)
    }

    fn judge_address_for(&self, what: &str, address: &str, login: bool) -> Vec<Verdict> {
        let Ok(url) = crate::address::parse(address) else {
            return Vec::new();
        };
        let mut said = Vec::new();
        if login && crate::address::holds_login(&url) {
            said.push(self.judge(
                Fact::AddressLogin,
                true,
                &format!(
                    "{what} holds a login: a key goes in the key field, a password in the password field"
                ),
            ));
        }
        if let Some(note) = crate::address::plain_http_note(what, address) {
            said.push(self.judge(Fact::PlainHttp, true, &note));
        }
        said.retain(|verdict| *verdict != Verdict::Met);
        said
    }

    /// The policy's name: what canoa.cfg's `policy` names, `default` when it names none.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The rules, by key.
    #[must_use]
    pub fn profile(&self) -> &Profile {
        &self.profile
    }

    /// The rules of the person's own file that were not used, because an install's or a system's rule holds the same key, each in
    /// words that say which.
    #[must_use]
    pub fn ignored(&self) -> &[String] {
        &self.ignored
    }

    /// What the policy says of `fact` holding `value`. `what` says in words which setting holds it (`account work: base_url is plain
    /// http to host: ...`); the verdict adds the policy and the rule.
    #[must_use]
    pub fn judge(&self, fact: Fact, value: bool, what: &str) -> Verdict {
        let Ok(key) = fact.key().parse::<KeyPath>() else {
            return Verdict::Met;
        };
        let Some(rule) = self.profile.rule(&key) else {
            return Verdict::Met;
        };
        let mut facts = Facts::default();
        fact.set(&mut facts, value);
        let mut report = Report::new(&self.description);
        self.profile.judge(&self.description, &facts, &mut report);
        let unmet = report.unmet().any(|finding| finding.key() == &key);
        if !unmet {
            return Verdict::Met;
        }
        let expected = expectation(rule.expect());
        match rule.on_unmet() {
            Response::Refuse => Verdict::Refused(format!(
                "policy {} refuses it: {what} (rule {} expects {expected})",
                self.name,
                fact.key(),
            )),
            _ => Verdict::Reported(format!(
                "{what} (policy {}, rule {} expects {expected})",
                self.name,
                fact.key(),
            )),
        }
    }
}

/// An expectation in a few words.
fn expectation(expect: &Expect) -> String {
    match expect {
        Expect::Equal(value) => value.clone(),
        Expect::OneOf(values) => format!("one of {}", values.join(", ")),
        Expect::Within { min, max } => format!(
            "{} to {}",
            min.as_deref().unwrap_or("any"),
            max.as_deref().unwrap_or("any")
        ),
        Expect::AtLeast(value) => format!("at least {value}"),
        Expect::AtMost(value) => format!("at most {value}"),
        other => format!("{other:?}").to_lowercase(),
    }
}

/// What a layer of canoa.cfg is to the policy.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Role {
    /// An install's or a system's layer, or one an extension fixes: its rules are limits the person's own layers sit under.
    Limit,
    /// The person's own layers, and the defaults an extension gives below them.
    Own,
}

/// One layer of canoa.cfg, as far as the policy is concerned.
#[derive(Debug, Clone)]
pub struct Layer<'a> {
    /// How the person is told of it (`the system's canoa.cfg (/etc/canoa/canoa.cfg)`).
    pub label: &'a str,
    /// What it is to the policy.
    pub role: Role,
    /// Its `policy` key: the policy the layer puts in force.
    pub policy: Option<&'a str>,
    /// Its `[policies]` table: policies by name, each a table of rules by key.
    pub policies: Option<&'a toml::Table>,
}

/// The rules of the policy `name` in `layers` that are of `role`, lowest layer first, the later laid over the earlier.
fn gathered(
    layers: &[Layer<'_>],
    role: Role,
    named: impl Fn(&Layer<'_>) -> Option<String>,
) -> Result<Option<(String, Profile)>, String> {
    let mut found: Option<(String, Profile)> = None;
    for layer in layers.iter().filter(|layer| layer.role == role) {
        let Some(name) = named(layer) else { continue };
        let table = layer
            .policies
            .and_then(|policies| policies.get(&name))
            .and_then(toml::Value::as_table);
        let Some(table) = table else {
            if name == DEFAULT {
                continue;
            }
            return Err(format!(
                "policy {name}: {} names it and holds no [policies.{name}]",
                layer.label
            ));
        };
        let profile = profile_of(&name, table)?;
        found = Some(match found {
            Some((_, below)) => (name, below.merge(&profile)),
            None => (name, profile),
        });
    }
    Ok(found)
}

/// The policy in force for `layers`, lowest first.
///
/// The person's own layers name the policy (`policy`, the last one that sets it, `default` when none does); its rules are the
/// shipped policy's with the rules of `[policies.NAME]` laid over them. A [`Role::Limit`] layer puts a policy in force of its own
/// (its `policy`, `default` when it sets none) and only the rules it writes count: each holds the same key in the person's policy
/// whatever that says. A rule the person wrote for a key a limit holds, and differs from it, is not used and is listed by
/// [`Policy::ignored`].
///
/// # Errors
///
/// The reason a `[policies]` table cannot be read: a rule that is not one, a key that is no setting, a policy named and not written.
pub fn from_layers(layers: &[Layer<'_>]) -> Result<Policy, String> {
    let selected = layers
        .iter()
        .filter(|layer| layer.role == Role::Own)
        .filter_map(|layer| layer.policy)
        .next_back()
        .unwrap_or(DEFAULT)
        .to_owned();
    let mut policy = Policy::shipped();
    policy.name.clone_from(&selected);
    // A layer that sets no policy of its own still writes rules for the one in force.
    let own = gathered(layers, Role::Own, |_| Some(selected.clone()))?;
    let own_rules = own.as_ref().map(|(_, profile)| profile.clone());
    if let Some(rules) = &own_rules {
        policy.profile = policy.profile.merge(rules);
    }
    let limits = gathered(layers, Role::Limit, |layer| {
        Some(layer.policy.unwrap_or(DEFAULT).to_owned())
    })?;
    if let Some((_, limits)) = limits {
        for (key, rule) in limits.entries() {
            if let Some(mine) = own_rules.as_ref().and_then(|own| own.rule(key))
                && mine != rule
            {
                policy.ignored.push(format!(
                    "policy {selected}: your rule for {key} is not used: an install or system layer sets it",
                ));
            }
            policy.profile.insert(key.clone(), rule.clone());
        }
    }
    Ok(policy)
}

static CURRENT: RwLock<Option<Arc<Policy>>> = RwLock::new(None);

/// Puts `policy` in force for the whole process: what [`current`] answers to a library that has no policy handed to it (the
/// kubeconfig of `canoa-containers`).
pub fn install(policy: Arc<Policy>) {
    *CURRENT
        .write()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(policy);
}

/// The policy [`install`] put in force, or the shipped one.
#[must_use]
pub fn current() -> Arc<Policy> {
    CURRENT
        .read()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clone()
        .unwrap_or_else(|| Arc::new(Policy::shipped()))
}

impl fmt::Display for Policy {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "policy {} ({} rules)", self.name, self.profile.len())
    }
}

impl fmt::Display for Fact {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.key())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn table(text: &str) -> toml::Table {
        text.parse().expect("toml")
    }

    fn rule(value: &str, on_unmet: &str) -> String {
        format!("expect = \"equal\"\nvalue = \"{value}\"\non_unmet = \"{on_unmet}\"\n")
    }

    #[test]
    fn the_shipped_policy_parses_and_every_key_in_it_is_a_setting() {
        let policy = Policy::shipped();
        names_only_settings(policy.profile()).expect("every rule names a setting");
        assert_eq!(policy.profile().len(), Fact::ALL.len());
        for fact in Fact::ALL {
            let key: KeyPath = fact.key().parse().expect("key");
            assert!(policy.profile().rule(&key).is_some(), "{fact}");
        }
    }

    #[test]
    fn the_shipped_policy_judges_each_fact_as_canoa_did_before_policies() {
        let policy = Policy::shipped();
        let note = |fact, value| policy.judge(fact, value, "an address");
        assert_eq!(note(Fact::PlainHttp, false), Verdict::Met);
        assert!(matches!(note(Fact::PlainHttp, true), Verdict::Reported(_)));
        assert_eq!(note(Fact::PlainWebsocket, false), Verdict::Met);
        assert!(matches!(
            note(Fact::PlainWebsocket, true),
            Verdict::Reported(_)
        ));
        assert_eq!(note(Fact::AddressLogin, false), Verdict::Met);
        assert!(note(Fact::AddressLogin, true).is_refused());
        assert_eq!(note(Fact::KubernetesVerifyServer, true), Verdict::Met);
        assert!(note(Fact::KubernetesVerifyServer, false).is_refused());
        assert_eq!(note(Fact::KubernetesPlainHttp, false), Verdict::Met);
        assert!(note(Fact::KubernetesPlainHttp, true).is_refused());
        assert_eq!(note(Fact::InstallElevated, false), Verdict::Met);
        assert!(note(Fact::InstallElevated, true).is_refused());
        assert_eq!(note(Fact::DownloadChecked, true), Verdict::Met);
        assert!(note(Fact::DownloadChecked, false).is_refused());
    }

    #[test]
    fn a_refusal_names_the_policy_the_rule_and_the_setting() {
        let text = Policy::shipped()
            .judge(
                Fact::AddressLogin,
                true,
                "account work: base_url holds a login",
            )
            .text()
            .expect("refused")
            .to_owned();
        for part in ["policy default", "address.login", "account work: base_url"] {
            assert!(text.contains(part), "{text}");
        }
    }

    fn layer<'a>(
        label: &'a str,
        role: Role,
        policy: Option<&'a str>,
        policies: Option<&'a toml::Table>,
    ) -> Layer<'a> {
        Layer {
            label,
            role,
            policy,
            policies,
        }
    }

    #[test]
    fn a_persons_policy_changes_the_outcome_of_a_rule() {
        let mine = table(&format!(
            "[mine.\"address.login\"]\n{}[mine.\"network.plain_http\"]\n{}",
            rule("false", "report"),
            rule("false", "refuse"),
        ));
        let policy = from_layers(&[layer(
            "your canoa.cfg",
            Role::Own,
            Some("mine"),
            Some(&mine),
        )])
        .expect("policy");
        assert_eq!(policy.name(), "mine");
        assert!(matches!(
            policy.judge(Fact::AddressLogin, true, "x"),
            Verdict::Reported(_)
        ));
        assert!(policy.judge(Fact::PlainHttp, true, "x").is_refused());
        // What the person left out is the shipped policy's.
        assert!(policy.judge(Fact::InstallElevated, true, "x").is_refused());
    }

    #[test]
    fn a_rule_that_expects_any_value_lets_it_through() {
        let mine = table("[default.\"store.install_elevated\"]\nexpect = \"any\"\n");
        let policy =
            from_layers(&[layer("your canoa.cfg", Role::Own, None, Some(&mine))]).expect("policy");
        assert_eq!(policy.judge(Fact::InstallElevated, true, "x"), Verdict::Met);
    }

    #[test]
    fn a_limit_of_an_install_or_a_system_holds_against_the_persons_rule_for_the_same_key() {
        let system = table(&format!(
            "[default.\"address.login\"]\n{}",
            rule("false", "refuse")
        ));
        let mine = table("[default.\"address.login\"]\nexpect = \"any\"\n");
        let policy = from_layers(&[
            layer("the system's canoa.cfg", Role::Limit, None, Some(&system)),
            layer("your canoa.cfg", Role::Own, None, Some(&mine)),
        ])
        .expect("policy");
        assert!(policy.judge(Fact::AddressLogin, true, "x").is_refused());
        assert_eq!(policy.ignored().len(), 1, "{:?}", policy.ignored());
        assert!(policy.ignored()[0].contains("address.login"));
        // A key the limit does not hold is the person's to change.
        let mine = table("[default.\"network.plain_http\"]\nexpect = \"any\"\n");
        let policy = from_layers(&[
            layer("the system's canoa.cfg", Role::Limit, None, Some(&system)),
            layer("your canoa.cfg", Role::Own, None, Some(&mine)),
        ])
        .expect("policy");
        assert_eq!(policy.judge(Fact::PlainHttp, true, "x"), Verdict::Met);
        assert!(policy.ignored().is_empty());
    }

    #[test]
    fn a_limit_holds_whichever_policy_the_person_puts_in_force() {
        let install = table(&format!(
            "[default.\"store.download_checked\"]\n{}",
            rule("true", "refuse")
        ));
        let mine = table("[mine.\"store.download_checked\"]\nexpect = \"any\"\n");
        let policy = from_layers(&[
            layer("the installed canoa.cfg", Role::Limit, None, Some(&install)),
            layer("your canoa.cfg", Role::Own, Some("mine"), Some(&mine)),
        ])
        .expect("policy");
        assert!(policy.judge(Fact::DownloadChecked, false, "x").is_refused());
    }

    #[test]
    fn a_key_that_is_no_setting_a_policy_not_written_and_a_rule_that_is_not_one_are_refused() {
        let unknown = table(&format!(
            "[default.\"network.nothing\"]\n{}",
            rule("a", "report")
        ));
        let why = from_layers(&[layer("x", Role::Own, None, Some(&unknown))]).expect_err("unknown");
        assert!(
            why.contains("policy default") && why.contains("nothing"),
            "{why}"
        );
        let none = table("");
        let why = from_layers(&[layer(
            "your canoa.cfg",
            Role::Own,
            Some("strict"),
            Some(&none),
        )])
        .expect_err("not written");
        assert!(why.contains("strict"), "{why}");
        let bad = table("[default.\"network.plain_http\"]\nexpect = \"sometimes\"\n");
        assert!(from_layers(&[layer("x", Role::Own, None, Some(&bad))]).is_err());
    }
}
