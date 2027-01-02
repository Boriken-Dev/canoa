use super::*;

const NOW: i64 = 1_700_000_000;

fn model(id: &str, resolved: Option<&str>) -> ModelInfo {
    let mut model = ModelInfo::new(id);
    model.resolved = resolved.map(str::to_owned);
    model
}

fn bucket(id: &str, models: Coverage, used: u64) -> Bucket {
    let mut bucket = Bucket::new(id);
    bucket.models = models;
    bucket.used = Some(used);
    bucket.limit = Some(1000);
    bucket.status = Status::Ok;
    bucket
}

fn only(named: &str) -> Coverage {
    Coverage::Only {
        models: vec![named.to_owned()],
    }
}

fn report(buckets: Vec<Bucket>) -> UsageReport {
    let mut report = UsageReport::new();
    report.buckets = buckets;
    report
}

fn said(families: &[ModelFamily]) -> Vec<(&str, bool, Option<u16>)> {
    families
        .iter()
        .map(|each| (each.name.as_str(), each.unlimited, each.left_permille))
        .collect()
}

#[test]
fn a_family_drops_the_version_the_date_the_tag_and_the_providers_path() {
    let listed = [
        model("default", Some("claude-opus-4-1-20250805")),
        model("opus", Some("claude-opus-4-1-20250805")),
        model("vendor/claude-3-5-haiku-20241022", None),
        model("gpt-5.1-codex", None),
        model("llama3.2:latest", None),
        model("gemini-2.5-pro", None),
        // An alias for nothing the list says is no family of its own.
        model("default", None),
    ];
    let names: Vec<String> = families(&listed, None, NOW, None)
        .into_iter()
        .map(|each| each.name)
        .collect();
    assert_eq!(
        names,
        [
            "claude-opus",
            "claude-haiku",
            "gpt-codex",
            "llama3.2",
            "gemini-pro"
        ]
    );
}

#[test]
fn a_family_no_limit_covers_is_unlimited_and_one_nothing_is_said_of_is_unknown() {
    let listed = [
        model("opus", Some("claude-opus-4-1")),
        model("sonnet", Some("claude-sonnet-4-5")),
        model("claude-fable-2", None),
    ];
    // Claude names a model's own window by a bare word or its display name.
    let held = report(vec![
        bucket("seven_day_opus", only("opus"), 620),
        bucket("seven_day_model_fable_2", only("fable 2"), 100),
    ]);
    assert_eq!(
        said(&families(&listed, Some(&held), NOW, None)),
        [
            ("claude-opus", false, Some(380)),
            ("claude-sonnet", true, None),
            ("claude-fable", false, Some(900)),
        ]
    );
    // No report, and a provider that offers none, say nothing of any family.
    let none = UsageReport::unsupported("billed by use");
    for given in [None, Some(&none), Some(&report(Vec::new()))] {
        assert!(
            families(&listed, given, NOW, None)
                .iter()
                .all(|each| !each.unlimited && each.left_permille.is_none())
        );
    }
}

#[test]
fn the_least_left_of_the_covering_limits_counts_and_a_count_of_this_hosts_is_no_limit() {
    let listed = [model("gpt-5", None), model("gpt-5-mini", None)];
    let mut recorded = bucket("recorded_today", Coverage::All, 999);
    recorded.source = Source::Other("recorded".to_owned());
    let held = report(vec![
        recorded.clone(),
        bucket("five_hour", Coverage::All, 250),
        bucket("weekly", only("gpt-5"), 700),
    ]);
    // `gpt-5` names that model alone, not every model whose name has those words.
    assert_eq!(
        said(&families(&listed, Some(&held), NOW, None)),
        [("gpt", false, Some(300)), ("gpt-mini", false, Some(750))]
    );
    // Only what this host counted: the provider holds the account to nothing it reports.
    assert_eq!(
        said(&families(&listed, Some(&report(vec![recorded])), NOW, None)),
        [("gpt", false, None), ("gpt-mini", false, None)]
    );
}

#[test]
fn releases_that_different_limits_cover_are_listed_apart() {
    let listed = [
        model("claude-opus-4-1-20250805", None),
        model("claude-opus-5", None),
        model("claude-opus-5[1m]", None),
        model("claude-sonnet-4-5", None),
        model("claude-sonnet-5", None),
    ];
    let held = report(vec![
        bucket("five_hour", Coverage::All, 100),
        bucket("old_opus", only("claude-opus-4-1"), 1000),
    ]);
    assert_eq!(
        said(&families(&listed, Some(&held), NOW, None)),
        [
            ("claude-opus-4-1", false, Some(0)),
            ("claude-opus-5", false, Some(900)),
            ("claude-sonnet", false, Some(900)),
        ]
    );
}

#[test]
fn a_named_window_reaches_a_model_listed_with_a_tag() {
    let listed = [model("claude-fable-2[1m]", None)];
    let held = report(vec![
        bucket("five_hour", Coverage::All, 100),
        bucket("seven_day_model_fable_2", only("Fable 2"), 1000),
    ]);
    assert_eq!(
        said(&families(&listed, Some(&held), NOW, None)),
        [("claude-fable", false, Some(0))]
    );
}

#[test]
fn an_effort_the_vendor_writes_into_an_id_is_no_family() {
    let listed = [
        model("gemini-4-neon-high", None),
        model("gemini-4-neon-low", None),
    ];
    let held = report(vec![bucket("neon", only("gemini-4-neon"), 250)]);
    assert_eq!(
        said(&families(&listed, Some(&held), NOW, Some("antigravity"))),
        [("gemini-neon", false, Some(750))]
    );
    // Another agent's ids are read as they are written.
    let names: Vec<String> = families(&listed, None, NOW, None)
        .into_iter()
        .map(|each| each.name)
        .collect();
    assert_eq!(names, ["gemini-neon-high", "gemini-neon-low"]);
}

#[test]
fn a_named_limit_that_matches_nothing_listed_leaves_the_others_unknown() {
    let listed = [model("gpt-5", None), model("gpt-5-mini", None)];
    let held = report(vec![
        bucket("weekly", only("gpt-5"), 700),
        bucket("elsewhere", only("some-other-model"), 100),
    ]);
    assert_eq!(
        said(&families(&listed, Some(&held), NOW, None)),
        [("gpt", false, Some(300)), ("gpt-mini", false, None)]
    );
}

#[test]
fn a_window_that_ended_still_covers_and_gives_no_figure() {
    let mut ended = bucket("five_hour", Coverage::All, 500);
    ended.refill = Refill::FixedWindow {
        length: None,
        resets_at: Some(NOW - 1),
    };
    let listed = [model("gpt-5", None)];
    assert_eq!(
        said(&families(&listed, Some(&report(vec![ended])), NOW, None)),
        [("gpt", false, None)]
    );
}

#[test]
fn a_roles_listing_names_each_members_families_within_its_width() {
    use crate::run::standing::{MemberRow, Reading, RoleRow, roles_text};
    let families = (0..6)
        .map(|at| ModelFamily {
            name: format!("family-number-{at}"),
            unlimited: true,
            left_permille: None,
        })
        .collect();
    let member = MemberRow {
        id: "Claude/work".to_owned(),
        agent: "Claude".to_owned(),
        account: Some("work".to_owned()),
        model: None,
        priority: 0,
        max_concurrent: None,
        login: "work".to_owned(),
        runs: Some(0),
        serving: true,
        why_not: None,
        refused_at: None,
        refused_kind: None,
        refused_said: None,
        usage: Reading::default(),
        models: Some(crate::control::typed_wire::Typed(AccountModels {
            families,
            ..AccountModels::default()
        })),
    };
    let lines = roles_text(&[RoleRow {
        name: "coder".to_owned(),
        strategy: "priority".to_owned(),
        serving: None,
        soonest: None,
        members: vec![member],
    }]);
    let said = lines.join("\n");
    for at in 0..6 {
        assert!(
            said.contains(&format!("family-number-{at} unlimited")),
            "{said}"
        );
    }
    assert!(
        lines.iter().all(|line| line.chars().count() <= 100),
        "{said}"
    );
}

#[test]
fn a_listing_line_says_each_family_or_why_there_is_no_list() {
    let mut models = AccountModels {
        families: vec![
            ModelFamily {
                name: "claude-opus".to_owned(),
                unlimited: false,
                left_permille: Some(380),
            },
            ModelFamily {
                name: "claude-sonnet".to_owned(),
                unlimited: true,
                left_permille: None,
            },
            ModelFamily {
                name: "claude-haiku".to_owned(),
                unlimited: false,
                left_permille: None,
            },
        ],
        ..AccountModels::default()
    };
    assert_eq!(
        text(&models),
        "models claude-opus 38.0% left, claude-sonnet unlimited, claude-haiku"
    );
    models.stale_because = Some("HTTP 500".to_owned());
    models.age_seconds = Some(720);
    assert!(text(&models).ends_with("(as listed 12 min ago: HTTP 500)"));
    models = AccountModels {
        unknown_because: Some("nobody is signed in".to_owned()),
        ..AccountModels::default()
    };
    assert_eq!(text(&models), "models unknown: nobody is signed in");
    // A login a chat holds is no fault.
    models = AccountModels {
        unknown_because: Some("in use by a chat".to_owned()),
        not_read: Some("in_use".to_owned()),
        ..AccountModels::default()
    };
    assert_eq!(text(&models), "models: in use by a chat");
}
