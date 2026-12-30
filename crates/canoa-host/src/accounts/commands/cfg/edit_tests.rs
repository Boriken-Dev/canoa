//! What an edit of canoa.cfg in TOML leaves of the person's file.

use super::*;

/// The settings `text` holds, read as canoa.cfg is.
fn table(text: &str) -> Map {
    let value = crate::format::read(text.as_bytes(), anycfg::Options::new().name("a.toml"))
        .expect("a table");
    Map::try_from(value).expect("a table")
}

/// `text` with the value at `at` set.
fn set(text: &str, at: &[&str], value: impl Into<Value>) -> String {
    let value = value.into();
    edit_cfg(Path::new("canoa.cfg"), text, &Change::Set(at, &value)).expect("edited")
}

/// `text` with what is at `at` gone.
fn removed(text: &str, at: &[&str]) -> String {
    edit_cfg(Path::new("canoa.cfg"), text, &Change::Remove(at)).expect("edited")
}

const PERSON: &str = "\
# my canoa.cfg
[appearance]
mode = \"dark\"   # night owl
look = \"canoa\"

# who may connect
[host.agents.a] # the first
harness = \"claude\"
accounts = [\"x\"]

[usage]
warn_permille = 800
";

#[test]
fn a_key_set_under_tables_the_file_lacks_makes_its_table_after_what_the_file_has() {
    for text in [PERSON, "# only a comment\n"] {
        let out = set(text, &["host", "native", "program"], "canoa");
        assert!(out.starts_with(text), "{out}");
        assert!(
            out.ends_with("\n[host.native]\nprogram = \"canoa\"\n"),
            "{out}"
        );
    }
}

#[test]
fn a_set_table_changes_its_keys_and_leaves_every_other_byte() {
    let out = set(
        PERSON,
        &["appearance"],
        table("mode = \"light\"\nlook = \"canoa\"\n"),
    );
    assert_eq!(
        out,
        PERSON.replace("mode = \"dark\"   #", "mode = \"light\"   #")
    );
}

#[test]
fn a_key_the_new_table_lacks_goes_and_one_it_has_is_added_where_the_table_is() {
    let out = set(
        PERSON,
        &["appearance"],
        table("look = \"canoa\"\ndensity = \"verbose\"\n"),
    );
    assert!(!out.contains("mode"), "{out}");
    assert!(out.contains("density = \"verbose\""), "{out}");
    assert!(out.contains("# my canoa.cfg"), "{out}");
    assert!(
        out.contains("# who may connect\n[host.agents.a] # the first"),
        "{out}"
    );
    assert!(out.contains("[usage]\nwarn_permille = 800\n"), "{out}");
}

#[test]
fn a_table_the_file_lacks_is_added_after_the_others_whatever_the_file_ends_with() {
    for text in [PERSON, "[a]\nx = 1", "", "# only a comment\n"] {
        let out = set(text, &["new"], table("k = 1\n"));
        assert!(out.starts_with(text), "{out}");
        assert!(out.trim_end().ends_with("[new]\nk = 1"), "{out}");
        table(&out);
    }
}

#[test]
fn a_table_made_under_tables_the_file_has_is_a_header_of_its_own_beside_them() {
    let out = set(
        PERSON,
        &["host", "pools", "p"],
        table("standard = \"s\"\naccounts = [\"a\", \"b\"]\n"),
    );
    assert!(
        out.contains("[host.pools.p]\nstandard = \"s\"\naccounts = [\"a\", \"b\"]\n"),
        "{out}"
    );
    assert!(out.starts_with(PERSON.trim_end()), "{out}");
}

#[test]
fn a_name_is_quoted_only_when_it_has_to_be_and_found_again_as_written() {
    for name in ["plain-1_x", "a b", "a.b", "café", "naïve \"one\"", "日本"] {
        let out = set(
            "[host]\n",
            &["host", "accounts", name],
            table("harness = \"claude\"\n"),
        );
        let again = set(&out, &["host", "accounts", name, "kind"], "k");
        let read: toml::Table = toml::from_str(&again).expect("the result is TOML");
        let accounts = read["host"]["accounts"].as_table().expect("accounts");
        assert_eq!(accounts.len(), 1, "{name}: {again}");
        assert_eq!(
            accounts[name]["harness"].as_str(),
            Some("claude"),
            "{again}"
        );
        assert_eq!(accounts[name]["kind"].as_str(), Some("k"), "{again}");
    }
    let plain = set("", &["host", "accounts", "work"], table("k = 1\n"));
    assert!(plain.contains("[host.accounts.work]"), "{plain}");
}

#[test]
fn a_header_with_a_comment_or_spaces_is_found_and_edited_not_added_again() {
    let text = "[ host . agents . a ]   # mine\nharness = \"claude\"\n";
    let list: List = ["x"].into_iter().collect();
    let out = set(text, &["host", "agents", "a", "accounts"], list);
    assert!(out.contains("# mine"), "{out}");
    assert_eq!(out.matches("harness").count(), 1, "{out}");
    let read: toml::Table = toml::from_str(&out).expect("the result is TOML");
    assert_eq!(
        read["host"]["agents"]["a"]["accounts"][0].as_str(),
        Some("x"),
        "{out}"
    );
}

#[test]
fn removing_a_table_takes_its_comment_and_blank_line_and_nothing_else() {
    assert_eq!(
        removed(PERSON, &["host", "agents", "a"]),
        "# my canoa.cfg\n[appearance]\nmode = \"dark\"   # night owl\nlook = \"canoa\"\n\n[usage]\nwarn_permille = 800\n"
    );
    assert_eq!(removed(PERSON, &["host", "agents", "none"]), PERSON);
    assert_eq!(removed(PERSON, &["nothing", "here"]), PERSON);
    assert_eq!(
        removed(PERSON, &["host", "agents", "a", "accounts"]),
        PERSON.replace("accounts = [\"x\"]\n", "")
    );
}

#[test]
fn what_is_equal_is_left_as_the_person_spelled_it() {
    let text = "[t]\nbig = 0x10   # hex\nname = 'single'\nlist = [ 1,2 ]\nwhen = 2024-05-01T10:00:00Z   # when\n";
    let same =
        table("big = 16\nname = \"single\"\nlist = [1, 2]\nwhen = \"2024-05-01T10:00:00Z\"\n");
    assert_eq!(set(text, &["t"], same), text);
}

#[test]
fn nested_tables_arrays_and_numbers_are_written_as_the_value_they_are() {
    let value = table(
        "kind = \"k\"\nn = 3\nf = 1.5\nok = true\nlist = [1, 2]\nmixed = [{ a = 1 }]\n[settings]\ndeep = \"yes\"\n[settings.more]\nx = 1\n",
    );
    let out = set("", &["secrets"], value.clone());
    assert_eq!(table(&out)["secrets"], Value::from(value), "{out}");
}

#[test]
fn a_null_and_bytes_are_refused() {
    for given in [Value::null(), Value::from(vec![1_u8, 2])] {
        let mut inner = Map::new();
        inner.set("given", given);
        let value = Value::from(inner);
        let edit = edit_cfg(
            Path::new("canoa.cfg"),
            "[t]\nx = 1\n",
            &Change::Set(&["t"], &value),
        );
        assert!(edit.is_err(), "{edit:?}");
    }
}
