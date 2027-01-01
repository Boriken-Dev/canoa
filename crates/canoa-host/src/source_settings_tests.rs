use serde_json::{Value, json};

use super::*;

fn policy_of(rules: &str) -> Policy {
    let config =
        Config::from_str_in(rules, &crate::test_isolation::temp_dir()).expect("canoa.cfg parses");
    (*config.policy).clone()
}

fn schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "isolation": {"type": "string", "enum": ["isolated", "inherit"], "default": "isolated"},
            "workers": {"type": ["integer", "null"]},
            "dirs": {"type": "array", "items": {"type": "string"}, "default": []},
            "limits": {"type": "object", "properties": {
                "memory": {"type": "integer", "default": 512},
                "swap": {"type": "boolean"}
            }}
        }
    })
}

fn settings(json: Value) -> Map<String, Value> {
    json.as_object().cloned().expect("an object")
}

const RULES: &str = "[policies.default.\"source.isolation\"]\nexpect = \"equal\"\nvalue = \"isolated\"\non_unmet = \"refuse\"\n\n\
    [policies.default.\"source.limits.memory\"]\nexpect = \"within\"\nmin = \"64\"\nmax = \"1024\"\n\n\
    [policies.default.\"source.dirs\"]\nexpect = \"subset_of\"\nvalues = [\"a\", \"b\"]\n";

#[test]
fn with_no_rule_for_a_source_setting_nothing_is_said_of_any() {
    let shipped = Policy::shipped();
    let said = judge(
        &shipped,
        "host.providers.p.source_settings",
        &schema(),
        &settings(json!({"isolation": "inherit", "limits": {"memory": 1}})),
    );
    assert!(said.is_empty(), "{said:?}");
}

#[test]
fn a_value_is_read_from_the_entry_else_the_schemas_default_and_judged_by_its_rule() {
    let policy = policy_of(RULES);
    // Nothing set: every setting holds its default, which meets each rule.
    assert!(judge(&policy, "p", &schema(), &Map::new()).is_empty());
    let said = judge(
        &policy,
        "host.providers.p.source_settings",
        &schema(),
        &settings(json!({"isolation": "inherit", "limits": {"memory": 4096}, "dirs": ["a", "z"]})),
    );
    let paths: Vec<&str> = said.iter().map(|each| each.path.as_str()).collect();
    assert_eq!(paths, ["dirs", "isolation", "limits.memory"], "{said:?}");
    let by = |path: &str| said.iter().find(|each| each.path == path).expect(path);
    // The rule's response decides: isolation refuses, the others report.
    assert!(by("isolation").verdict.is_refused());
    assert!(!by("limits.memory").verdict.is_refused());
    assert!(!by("dirs").verdict.is_refused());
    assert!(
        by("isolation")
            .text()
            .contains("host.providers.p.source_settings: source setting isolation"),
        "{}",
        by("isolation").text()
    );
    assert_eq!(
        refusal(&said).expect("one refuses"),
        by("isolation").text(),
        "the refusal is the rule's words"
    );
}

#[test]
fn an_unset_number_is_missing_only_for_a_rule_that_needs_a_value() {
    let policy = policy_of(
        "[policies.default.\"source.workers\"]\nexpect = \"at_most\"\nvalue = \"4\"\n\n\
         [policies.default.\"source.limits.swap\"]\nexpect = \"equal\"\nvalue = \"false\"\n",
    );
    // At most, with no value set, holds; equal, with none, does not.
    let said = judge(&policy, "p", &schema(), &Map::new());
    let paths: Vec<&str> = said.iter().map(|each| each.path.as_str()).collect();
    assert_eq!(paths, ["limits.swap"], "{said:?}");
    let said = judge(&policy, "p", &schema(), &settings(json!({"workers": 8})));
    let paths: Vec<&str> = said.iter().map(|each| each.path.as_str()).collect();
    assert_eq!(paths, ["limits.swap", "workers"], "{said:?}");
}

#[test]
fn a_setting_a_secret_holds_is_never_in_the_words() {
    let policy = policy_of(
        "[policies.default.\"source.isolation\"]\nexpect = \"equal\"\nvalue = \"isolated\"\n",
    );
    let said = judge(
        &policy,
        "p",
        &schema(),
        &settings(json!({"isolation": "SECRET-VALUE"})),
    );
    assert_eq!(said.len(), 1);
    assert!(
        !said[0].text().contains("SECRET-VALUE"),
        "{}",
        said[0].text()
    );
}

#[test]
fn a_file_that_is_no_source_says_nothing_and_leaves_the_refusal_to_the_load() {
    let policy = policy_of(RULES);
    let said = judge_file(
        &policy,
        "p",
        Path::new("no-such-source-file"),
        &settings(json!({"isolation": "inherit"})),
    );
    assert!(said.is_empty());
}
