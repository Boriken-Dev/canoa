//! The rules a policy holds for the settings a source file declares (`[policies.NAME."source.SETTING"]`).
//!
//! A source file states its settings as a schema, so which settings there are is not known to Canoa; a rule names one by its path in
//! that schema (`source.isolation`, `source.limits.memory`) and holds for every source file that declares a setting at that path. The
//! host reads the schema and the values and hands each setting here as a [`SourceSetting`]; the rule is compared the way every other
//! rule is, as a coqui-builder expectation over a value of the setting's type.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use coqui_builder::describe::Rank;
use coqui_builder::{
    Datum, Description, Entries, Inspect, KeyPath, Profile, Reason, Report, Response, Segment,
};

use super::{Policy, Verdict, expectation};

/// The key a rule of a source file's setting starts with.
pub const SOURCE_PREFIX: &str = "source";

/// The type a source file's schema gives a setting.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum SettingType {
    /// Text, or a closed set of names.
    Text,
    /// A whole number.
    Integer,
    /// Any number.
    Number,
    /// True or false.
    Boolean,
}

/// What a setting holds: nothing set and no default, one value as text, or the items of a list as text.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum SettingValue {
    /// Neither the entry nor the schema gives it a value.
    Unset,
    /// One value.
    One(String),
    /// The items of a list, in order.
    Items(Vec<String>),
}

/// One setting of a source file, as far as a rule is concerned.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceSetting {
    /// Its type, or its items' when it is a list.
    pub ty: SettingType,
    /// Whether the setting is a list of `ty`.
    pub list: bool,
    /// What it holds.
    pub value: SettingValue,
}

struct Held<'a> {
    ty: &'static str,
    value: &'a SettingValue,
}

impl Inspect for Held<'_> {
    fn at(&self, at: &[Segment]) -> Option<Datum> {
        match (self.value, at) {
            (SettingValue::One(text), []) => Some(Datum::new(self.ty, text.clone())),
            (SettingValue::Items(items), [index]) => items
                .get(index.as_index()?)
                .map(|text| Datum::new(self.ty, text.clone())),
            _ => None,
        }
    }

    fn entries(&self, at: &[Segment]) -> Option<Entries> {
        match (self.value, at) {
            (SettingValue::Items(items), []) => Some(Entries::Len(items.len())),
            _ => None,
        }
    }
}

fn leaf(ty: SettingType) -> (Description, &'static str) {
    let (mut description, name) = match ty {
        SettingType::Text => (Description::leaf::<String>(), "String"),
        SettingType::Integer => (Description::leaf::<i64>(), "i64"),
        SettingType::Number => (Description::leaf::<f64>(), "f64"),
        SettingType::Boolean => (Description::leaf::<bool>(), "bool"),
    };
    // A larger number ranks higher, which is what `at_least` and `at_most` compare along.
    if matches!(ty, SettingType::Integer | SettingType::Number) {
        description.notes_mut().rank = Some(Rank::Ascending);
    }
    (description, name)
}

impl Policy {
    /// Whether the policy holds a rule for any source file's setting: with none, nothing needs the file's schema read.
    #[must_use]
    pub fn has_source_rules(&self) -> bool {
        self.profile
            .entries()
            .iter()
            .any(|(key, _)| is_source_key(key))
    }

    /// What the policy says of the setting at `path` (`isolation`, `limits.memory`) of a source file, which `what` names in words
    /// (`source py: isolation`). A setting no rule names is met.
    #[must_use]
    pub fn judge_source_setting(&self, what: &str, path: &str, setting: &SourceSetting) -> Verdict {
        let key_text = format!("{SOURCE_PREFIX}.{path}");
        let Ok(key) = key_text.parse::<KeyPath>() else {
            return Verdict::Met;
        };
        let Some(rule) = self.profile.rule(&key) else {
            return Verdict::Met;
        };
        let (item, ty) = leaf(setting.ty);
        let description = if setting.list {
            Description::list(item)
        } else {
            item
        };
        let mut rules = Profile::new();
        rules.insert(KeyPath::root(), rule.clone());
        let mut report = Report::new(&description);
        rules.judge(
            &description,
            &Held {
                ty,
                value: &setting.value,
            },
            &mut report,
        );
        let Some(finding) = report.unmet().next() else {
            return Verdict::Met;
        };
        let expected = expectation(rule.expect());
        // A rule the setting's type cannot hold (a bound on text) is told as that and never refuses what it cannot judge.
        if matches!(
            finding.reason(),
            Some(Reason::NoOrdering | Reason::Custom(_) | Reason::UnknownKey)
        ) {
            return Verdict::Reported(format!(
                "{what}: rule {key_text} of policy {} expects {expected}, which a setting of this type cannot be compared with",
                self.name
            ));
        }
        match rule.on_unmet() {
            Response::Refuse => Verdict::Refused(format!(
                "policy {} refuses it: {what} (rule {key_text} expects {expected})",
                self.name
            )),
            _ => Verdict::Reported(format!(
                "{what} (policy {}, rule {key_text} expects {expected})",
                self.name
            )),
        }
    }
}

/// Whether `key` is the rule of a source file's setting: `source.` and at least one more segment.
pub(super) fn is_source_key(key: &KeyPath) -> bool {
    key.len() > 1
        && key
            .segments()
            .first()
            .and_then(Segment::as_key)
            .is_some_and(|first| first == SOURCE_PREFIX)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::policy::{Layer, Role, from_layers};

    fn policy(rules: &str) -> Policy {
        let document = guatiao_serde::text::toml::from_str(
            rules,
            guatiao::Alloc::rust(),
            guatiao_serde::Presentation::new(),
        )
        .expect("toml");
        let table: guatiao::Map = guatiao::TryAsRef::<guatiao::Map>::try_as_ref(&document)
            .expect("a table")
            .clone();
        from_layers(&[Layer {
            label: "your canoa.cfg",
            role: Role::Own,
            policy: None,
            policies: Some(&table),
        }])
        .expect("policy")
    }

    fn text(value: &str) -> SourceSetting {
        SourceSetting {
            ty: SettingType::Text,
            list: false,
            value: SettingValue::One(value.to_owned()),
        }
    }

    fn number(value: &str) -> SourceSetting {
        SourceSetting {
            ty: SettingType::Integer,
            list: false,
            value: SettingValue::One(value.to_owned()),
        }
    }

    #[test]
    fn the_shipped_policy_holds_no_rule_for_a_source_setting() {
        let shipped = Policy::shipped();
        assert!(!shipped.has_source_rules());
        assert_eq!(
            shipped.judge_source_setting("source p: isolation", "isolation", &text("inherit")),
            Verdict::Met
        );
    }

    #[test]
    fn an_allowed_value_is_met_and_another_is_reported_or_refused_as_the_rule_says() {
        let policy = policy(
            "[default.\"source.isolation\"]\nexpect = \"one_of\"\nvalues = [\"isolated\", \"sandboxed\"]\non_unmet = \"refuse\"\n\
             [default.\"source.mode\"]\nexpect = \"equal\"\nvalue = \"safe\"\n",
        );
        assert!(policy.has_source_rules());
        assert_eq!(
            policy.judge_source_setting("source p: isolation", "isolation", &text("isolated")),
            Verdict::Met
        );
        let refused =
            policy.judge_source_setting("source p: isolation", "isolation", &text("inherit"));
        assert!(refused.is_refused(), "{refused:?}");
        let said = refused.text().expect("text");
        for part in ["policy default", "source.isolation", "source p: isolation"] {
            assert!(said.contains(part), "{said}");
        }
        let reported = policy.judge_source_setting("source p: mode", "mode", &text("wild"));
        assert!(matches!(reported, Verdict::Reported(_)), "{reported:?}");
        // A setting no rule names is nobody's to judge.
        assert_eq!(
            policy.judge_source_setting("source p: other", "other", &text("anything")),
            Verdict::Met
        );
    }

    #[test]
    fn a_number_is_compared_by_value_and_a_bound_is_held_to_the_setting_that_can_order() {
        let policy = policy(
            "[default.\"source.limits.memory\"]\nexpect = \"within\"\nmin = \"64\"\nmax = \"1024\"\non_unmet = \"refuse\"\n\
             [default.\"source.workers\"]\nexpect = \"at_most\"\nvalue = \"4\"\n\
             [default.\"source.name\"]\nexpect = \"at_most\"\nvalue = \"4\"\non_unmet = \"refuse\"\n",
        );
        let memory =
            |value: &str| policy.judge_source_setting("m", "limits.memory", &number(value));
        assert_eq!(memory("512"), Verdict::Met);
        assert!(memory("2048").is_refused());
        assert!(memory("8").is_refused());
        assert_eq!(
            policy.judge_source_setting("w", "workers", &number("4")),
            Verdict::Met
        );
        assert!(matches!(
            policy.judge_source_setting("w", "workers", &number("5")),
            Verdict::Reported(_)
        ));
        // A bound on text cannot be compared: it is told, never a refusal.
        let said = policy.judge_source_setting("n", "name", &text("x"));
        assert!(matches!(said, Verdict::Reported(_)), "{said:?}");
    }

    #[test]
    fn a_list_is_compared_item_by_item_and_an_unset_setting_is_missing() {
        let policy = policy(
            "[default.\"source.dirs\"]\nexpect = \"subset_of\"\nvalues = [\"a\", \"b\"]\non_unmet = \"refuse\"\n\
             [default.\"source.token\"]\nexpect = \"required\"\non_unmet = \"refuse\"\n\
             [default.\"source.home\"]\nexpect = \"equal\"\nvalue = \"x\"\n",
        );
        let list = |items: &[&str]| SourceSetting {
            ty: SettingType::Text,
            list: true,
            value: SettingValue::Items(items.iter().map(|each| (*each).to_owned()).collect()),
        };
        assert_eq!(
            policy.judge_source_setting("d", "dirs", &list(&["a"])),
            Verdict::Met
        );
        assert!(
            policy
                .judge_source_setting("d", "dirs", &list(&["a", "c"]))
                .is_refused()
        );
        let unset = SourceSetting {
            ty: SettingType::Text,
            list: false,
            value: SettingValue::Unset,
        };
        assert!(
            policy
                .judge_source_setting("t", "token", &unset)
                .is_refused()
        );
        assert_eq!(
            policy.judge_source_setting("t", "token", &text("set")),
            Verdict::Met
        );
        assert!(matches!(
            policy.judge_source_setting("h", "home", &unset),
            Verdict::Reported(_)
        ));
    }
}
