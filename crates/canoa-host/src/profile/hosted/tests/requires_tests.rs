//! The overlays a profile's own require: which come in, what is said of them, and the consent they still need.

use super::*;

/// What a session of a profile that lists `listed` applies, lowest first, and what it says of whole overlays.
fn applied(temp: &Temp, listed: &[&str], extra: &str) -> (Vec<String>, Vec<Item>) {
    let offer = offer_of(
        temp,
        &config_with(&format!("overlays = {listed:?}\n{extra}")),
    );
    let host = &offer.profiles[0].1;
    let mut notes = Vec::new();
    let read = read_overlays(host, &mut notes);
    let layers = layers_of(host, &read, &BTreeMap::new(), None, &mut notes);
    let active = merge(&layers)
        .aos
        .iter()
        .map(|aos| aos.identity.clone())
        .collect();
    notes.retain(|note| note.key == "overlay");
    (active, notes)
}

fn manifest(temp: &Temp, name: &str, text: &str) {
    install_files(temp, name, &[("overlay.cfg", text)]);
}

/// What is said of the overlay `name`, which must be one thing.
fn said<'a>(notes: &'a [Item], name: &str) -> &'a Item {
    let layer = format!("overlay:{name}");
    let mut found = notes.iter().filter(|note| note.layer == layer);
    let note = found
        .next()
        .unwrap_or_else(|| panic!("nothing of {name} in {notes:?}"));
    assert!(found.next().is_none(), "{name} is said twice: {notes:?}");
    note
}

fn prepared(offer: &Offer, only: Option<&[String]>, task: bool) -> Result<Connection, String> {
    Connection::prepare_with(
        offer,
        0,
        "a",
        &lookup,
        Choices {
            only,
            ..Choices::default()
        },
        Starting {
            task,
            ..Starting::default()
        },
    )
}

fn report_of(connection: &Connection) -> Value {
    parts_for(connection, Some("claude-code"), &claude(), &lookup).report
}

/// The specification's `order-priority-name`: what is required comes in, and does not change the order.
#[test]
fn what_an_overlay_requires_is_applied_and_the_order_stays_by_priority_and_name() {
    let temp = temp_with_skill();
    manifest(&temp, "engineering", "name = \"engineering\"\n");
    manifest(
        &temp,
        "python",
        "requires = [\"engineering\"]\npriority = 300\n",
    );
    manifest(&temp, "team", "name = \"Alpha\"\npriority = 700\n");
    manifest(&temp, "zeta", "name = \"\"\n");
    let (active, notes) = applied(&temp, &["team", "python", "zeta"], "");
    assert_eq!(active, ["python", "engineering", "zeta", "team"]);
    let engineering = said(&notes, "engineering");
    assert_eq!(engineering.state, State::Applied);
    assert_eq!(engineering.how, "applied because python requires it");
    assert_eq!(
        notes.len(),
        1,
        "a listed overlay is not said to be required: {notes:?}"
    );
}

/// The specification's `requires-normalized`: names are compared normalized, and each overlay comes in once.
#[test]
fn a_required_name_is_normalized_and_an_overlay_two_require_comes_in_once() {
    let temp = temp_with_skill();
    manifest(&temp, "team-review", "requires = [\"Engineering_Base\"]\n");
    manifest(&temp, "engineering-base", "");
    manifest(
        &temp,
        "other",
        "requires = [\"team.review\", \"engineering-base\"]\n",
    );
    let (active, notes) = applied(&temp, &["other", "team-review"], "");
    assert_eq!(active, ["engineering-base", "other", "team-review"]);
    assert_eq!(
        said(&notes, "engineering-base").how,
        "applied because team-review, other requires it"
    );
}

/// The specification's `missing`: the one that requires it applies without it, and the report names both.
#[test]
fn a_requirement_that_is_not_installed_is_reported_with_who_requires_it_and_how_to_install_it() {
    let temp = temp_with_skill();
    manifest(
        &temp,
        "rust",
        "requires = [\"engineering\", \"toolchain\"]\n",
    );
    manifest(&temp, "engineering", "");
    let (active, notes) = applied(&temp, &["rust", "absent"], "");
    assert_eq!(active, ["engineering", "rust"]);
    let missing = said(&notes, "toolchain");
    assert_eq!(missing.state, State::Refused);
    for part in [
        "not installed",
        "install or sync it in Canoa",
        "required by rust, applied without it",
    ] {
        assert!(missing.how.contains(part), "{part}: {}", missing.how);
    }
    let absent = said(&notes, "absent");
    assert!(!absent.how.contains("required by"), "{}", absent.how);
    assert!(
        !temp.0.join("overlays/toolchain").exists(),
        "nothing is installed by itself"
    );
}

/// The specification's `cycle` and `self-cycle`: nothing in the chain applies, and what does not need it does.
#[test]
fn overlays_in_a_cycle_are_left_out_with_the_chain_and_the_others_apply() {
    let temp = temp_with_skill();
    manifest(&temp, "a", "requires = [\"b\"]\n");
    manifest(&temp, "b", "requires = [\"c\"]\n");
    manifest(&temp, "c", "requires = [\"a\"]\n");
    manifest(&temp, "itself", "requires = [\"itself\"]\n");
    manifest(&temp, "plain", "requires = [\"itself\"]\n");
    let (active, notes) = applied(&temp, &["a"], "");
    assert_eq!(active, [""; 0]);
    for name in ["a", "b", "c"] {
        assert_eq!(said(&notes, name).state, State::Refused);
        assert_eq!(
            said(&notes, name).how,
            "left out: it is in a cycle of requires (a -> b -> c -> a)"
        );
    }
    let (active, notes) = applied(&temp, &["a", "itself", "plain"], "");
    assert_eq!(active, ["plain"]);
    assert_eq!(
        said(&notes, "itself").how,
        "left out: it is in a cycle of requires (itself -> itself); required by plain, applied without it"
    );
    assert_eq!(said(&notes, "a").state, State::Refused, "both are reported");
}

/// A run does not start without a guard the person allowed, also where the overlay holding it is only required.
#[test]
fn a_task_does_not_start_without_a_required_overlay_whose_hooks_are_allowed() {
    let temp = temp_with_skill();
    manifest(&temp, "python", "requires = [\"Engineering\"]\n");
    let digest = format!("sha256:{}", "a".repeat(64));
    let listed = "overlays = [\"python\"]\n";
    let allowed = format!("{listed}allow_hooks = {{ engineering = \"{digest}\" }}\n");
    let refused =
        prepared(&offer_of(&temp, &config_with(&allowed)), None, true).expect_err("refused");
    assert!(
        refused.contains("allow_hooks") && refused.contains("required by python"),
        "{refused}"
    );
    // Without the allowance, and in a session a person reads the report of, it starts and says so.
    assert!(prepared(&offer_of(&temp, &config_with(listed)), None, true).is_ok());
    assert!(prepared(&offer_of(&temp, &config_with(&allowed)), None, false).is_ok());
}

const GUARD: &str = "[hooks]\npre-tool = { run = \"guard.py\", on_failure = \"refuse\" }\n";

/// A required overlay's hooks and servers are off until the same settings allow them as for one the profile lists.
#[test]
fn an_overlay_that_is_only_required_starts_nothing_the_person_did_not_allow() {
    let temp = temp_with_skill();
    manifest(&temp, "python", "requires = [\"team\", \"watch\"]\n");
    install_overlay(&temp);
    install_files(
        &temp,
        "watch",
        &[
            (
                "overlay.cfg",
                "[hooks]\nsession-start = { run = \"start.py\" }\n",
            ),
            ("start.py", "print('{}')\n"),
        ],
    );
    let config = "overlays = [\"python\"]\n";
    let connection = prepared(&offer_of(&temp, &config_with(config)), None, false).expect("starts");
    let report = report_of(&connection);
    let server = item(&report, "mcp.team");
    assert_eq!(server["state"], "off", "{report}");
    assert!(
        server["how"]
            .as_str()
            .is_some_and(|how| how.contains("allow_mcp")),
        "{report}"
    );
    let hooks = item(&report, "hooks.watch");
    assert_eq!(hooks["state"], "off", "{report}");
    assert!(
        hooks["how"]
            .as_str()
            .is_some_and(|how| how.contains("hook-not-allowed")),
        "{report}"
    );
    // The same digests that allow them in a profile that lists the overlays allow them here.
    let allowed = format!(
        "{config}allow_mcp = {{ team = {} }}\nallow_hooks = {{ watch = \"{}\" }}\n",
        server["digest"],
        digest_of(&temp, "overlays/watch")
    );
    let connection =
        prepared(&offer_of(&temp, &config_with(&allowed)), None, false).expect("starts");
    let report = report_of(&connection);
    assert_ne!(item(&report, "mcp.team")["state"], "off", "{report}");
    assert!(
        items_of(&report, "hooks.watch", "overlay:watch").is_empty(),
        "{report}"
    );
}

/// A guard that is off keeps its overlay out, and the note says which consent it lacks and who requires it.
#[test]
fn a_required_overlay_whose_guard_is_not_allowed_is_left_out_naming_the_setting() {
    let temp = temp_with_skill();
    manifest(&temp, "python", "requires = [\"engineering\"]\n");
    install_files(
        &temp,
        "engineering",
        &[("overlay.cfg", GUARD), ("guard.py", "print('{}')\n")],
    );
    let (active, notes) = applied(&temp, &["python"], "");
    assert_eq!(active, ["python"]);
    let out = said(&notes, "engineering");
    assert_eq!(out.state, State::Refused);
    assert!(
        out.how.contains("allow_hooks") && out.how.contains("required by python"),
        "{}",
        out.how
    );
    let digest = digest_of(&temp, "overlays/engineering");
    let (active, _) = applied(
        &temp,
        &["python"],
        &format!("allow_hooks = {{ engineering = \"{digest}\" }}\n"),
    );
    assert_eq!(active, ["engineering", "python"]);
}

/// An overlay that is itself left out brings nothing in.
#[test]
fn an_overlay_that_is_left_out_brings_nothing_it_requires() {
    let temp = temp_with_skill();
    manifest(
        &temp,
        "python",
        "requires = [\"engineering\"]\n[env]\nAOS_MINE = \"x\"\n",
    );
    manifest(&temp, "engineering", "");
    let (active, notes) = applied(&temp, &["python"], "");
    assert_eq!(active, [""; 0]);
    assert_eq!(notes.len(), 1, "{notes:?}");
    assert_eq!(said(&notes, "python").state, State::Refused);
}

/// The session's choice leaves out what nothing chosen requires; what is required comes back and says why.
#[test]
fn an_overlay_the_session_did_not_choose_comes_in_when_a_chosen_one_requires_it() {
    let temp = temp_with_skill();
    manifest(&temp, "python", "requires = [\"engineering\"]\n");
    manifest(&temp, "engineering", "");
    let offer = offer_of(
        &temp,
        &config_with("overlays = [\"python\", \"engineering\"]\n"),
    );
    let report = report_of(&prepared(&offer, Some(&["python".into()]), false).expect("starts"));
    let engineering = items_of(&report, "overlay", "overlay:engineering");
    assert_eq!(engineering.len(), 1, "{report}");
    assert_eq!(engineering[0]["state"], "applied", "{report}");
    assert_eq!(
        engineering[0]["how"], "applied because python requires it",
        "{report}"
    );
    let report = report_of(&prepared(&offer, Some(&[]), false).expect("starts"));
    for name in ["overlay:python", "overlay:engineering"] {
        let items = items_of(&report, "overlay", name);
        assert_eq!(items.len(), 1, "{report}");
        assert_eq!(items[0]["state"], "off", "{report}");
    }
}

/// A required overlay is the folder `[overlays]` names for it before an installed copy, held to its `pin`.
#[test]
fn a_required_overlay_is_read_from_the_folder_overlays_names_and_its_pin_is_checked() {
    let temp = temp_with_skill();
    manifest(&temp, "python", "requires = [\"engineering\"]\n");
    temp.write("mine/overlay.cfg", "[env]\nFROM = \"folder\"\n");
    let config = |pin: &str| {
        format!(
            "[overlays]\nEngineering = {{ dir = \"mine\"{pin} }}\n{}",
            config_with("overlays = [\"python\"]\n")
        )
    };
    let connection = prepared(&offer_of(&temp, &config("")), None, false).expect("starts");
    assert!(
        connection
            .env()
            .iter()
            .any(|(name, value)| name == "FROM" && value.expose() == "folder")
    );
    let other = format!(", pin = \"sha256:{}\"", "0".repeat(64));
    let connection = prepared(&offer_of(&temp, &config(&other)), None, false).expect("starts");
    let report = report_of(&connection);
    let out = items_of(&report, "overlay", "overlay:Engineering");
    assert_eq!(out.len(), 1, "{report}");
    assert_eq!(out[0]["state"], "refused", "{report}");
    let how = out[0]["how"].as_str().expect("text");
    assert!(
        how.contains("the pin in [overlays]") && how.contains("required by python"),
        "{how}"
    );
}
