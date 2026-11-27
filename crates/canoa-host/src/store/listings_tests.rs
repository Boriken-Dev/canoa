use serde_json::json;

use super::{SkillSpec, mcp_page, skills_listing};

const COMMIT: &str = "a1b2c3d4e5f60718293a4b5c6d7e8f9012345678";

fn parse(text: &str) -> SkillSpec {
    SkillSpec::parse(text).unwrap_or_else(|why| panic!("{text}: {why}"))
}

fn refused(text: &str) -> String {
    SkillSpec::parse(text).expect_err(text)
}

#[test]
fn a_skills_source_is_a_git_address_at_a_ref_a_folder_and_perhaps_one_skill() {
    let source = parse("git+https://github.com/anthropics/skills.git");
    assert_eq!(
        (&*source.repo, source.reference, &*source.path, source.only),
        ("https://github.com/anthropics/skills.git", None, "", None),
        "no ref follows the default branch"
    );
    let source = parse("git+https://github.com/o/r.git!/skills/pdf?ref=main");
    assert_eq!(
        (&*source.repo, source.reference.as_deref(), &*source.path),
        ("https://github.com/o/r.git", Some("main"), "skills/pdf")
    );
    let source = parse("git+https://example.test/team/skills.git?ref=v2.0.0");
    assert_eq!(source.reference.as_deref(), Some("v2.0.0"));
    let source = parse(&format!("git+https://example.test/s.git?ref={COMMIT}"));
    assert_eq!(source.reference.as_deref(), Some(COMMIT));
    let source = parse("git+https://example.test/team/skills.git?ref=release&skill=pdf");
    assert_eq!(
        (source.reference.as_deref(), source.only.as_deref()),
        (Some("release"), Some("pdf"))
    );
    let source = parse("git+ssh://git@example.org:2222/o/r.git");
    assert_eq!(source.repo, "ssh://git@example.org:2222/o/r.git");
    let source = parse("git+file:///home/ana/skills");
    assert_eq!(
        (&*source.repo, source.reference, &*source.path),
        ("file:///home/ana/skills", None, "")
    );
}

#[test]
fn what_cannot_be_a_source_is_refused_with_the_reason() {
    for (text, why) in [
        ("", "Name a source"),
        ("anthropics/skills", "not a git address"),
        ("https://github.com/o/r.git", "not a git address"),
        ("git+https://github.com/o/r.git!/../x", ".."),
        ("git+https://example.test/o/r.git?skill=a b", "skill name"),
        ("git+https://example.test/o/r.git?skill=-x", "skill name"),
        ("git+https://user:secret@example.test/o/r.git", "password"),
        ("git+https://example.test/o/r.git?ref=-x", "ref"),
        ("git+example.test/o/r.git", "starting https"),
        ("two\nlines", "not a git address"),
    ] {
        assert!(refused(text).contains(why), "{text:?}: {}", refused(text));
    }
}

#[test]
fn a_skills_listing_names_each_skill_and_the_source_that_holds_it() {
    let text = json!({"skills": [
        {"name": "pdf", "description": "Fill forms.", "source": "git+https://github.com/anthropics/skills.git", "path": "skills/pdf"},
        {"name": "lint", "source": "git+https://github.com/owner/repo.git!/tools/lint?ref=v2.0.0"},
        {"name": "PDF", "source": "git+https://github.com/owner/other.git"},
        {"description": "no name", "source": "git+https://github.com/o/r.git"},
        {"name": "nosource"},
        {"name": "bad name!", "source": "git+https://github.com/o/r.git"},
        {"name": "far", "source": "owner"},
        {"name": "up", "source": "git+https://github.com/o/r.git", "path": "../x"},
        {"name": "pinned", "source": "git+https://github.com/o/r.git", "ref": "-bad"},
        "not an entry",
    ]})
    .to_string();
    let listing = skills_listing(&text).expect("a listing");
    let by_name = |name: &str| {
        listing
            .skills
            .iter()
            .find(|skill| skill.name == name)
            .unwrap_or_else(|| panic!("no {name}"))
    };
    let pdf = by_name("pdf");
    assert_eq!(pdf.description, "Fill forms.");
    assert_eq!(pdf.source, "git+https://github.com/anthropics/skills.git");
    assert_eq!(pdf.path, "skills/pdf");
    assert_eq!(pdf.problem, None);
    let lint = by_name("lint");
    assert_eq!(lint.path, "tools/lint");
    assert_eq!(lint.reference.as_deref(), Some("v2.0.0"));
    assert_eq!(lint.problem, None);
    for name in ["bad name!", "far", "up", "pinned"] {
        assert!(by_name(name).problem.is_some(), "{name}");
    }
    // A name already listed (without regard to case), none, no source and a non-entry are left out and counted.
    assert_eq!(listing.skipped, 4);
    assert_eq!(listing.skills.len(), 6);
    assert!(!listing.truncated);
    assert_eq!(
        pdf.to_value()["source"],
        "git+https://github.com/anthropics/skills.git"
    );
    assert!(pdf.to_value().get("problem").is_none());
    assert!(by_name("far").to_value()["problem"].is_string());

    for wrong in ["", "[]", "{\"skills\": 3}", "{\"servers\": []}"] {
        assert!(skills_listing(wrong).is_err(), "{wrong}");
    }
}

#[test]
fn a_listing_is_cut_at_the_most_skills_one_lists() {
    let skills: Vec<_> = (0..super::MAX_SKILLS + 5)
        .map(|n| json!({"name": format!("s{n}"), "source": "git+https://github.com/o/r.git"}))
        .collect();
    let listing = skills_listing(&json!({"skills": skills}).to_string()).expect("listing");
    assert_eq!(listing.skills.len(), super::MAX_SKILLS);
    assert!(listing.truncated);
}

fn server(name: &str, description: &str, latest: bool) -> serde_json::Value {
    json!({
        "server": {"name": name, "title": name, "description": description, "version": "1.0.0"},
        "_meta": {"io.modelcontextprotocol.registry/official": {"isLatest": latest, "status": "active"}},
    })
}

#[test]
fn a_registry_page_keeps_the_latest_named_servers_and_narrows_to_a_search() {
    let text = json!({
        "servers": [
            server("io.example/files", "Reads files", true),
            server("io.example/old", "An old one", false),
            {"server": {"description": "no name"}},
            "nonsense",
            server("io.example/mail", "Sends mail", true),
        ],
        "metadata": {"nextCursor": "page2"},
    })
    .to_string();
    let page = mcp_page(&text, "").expect("a page");
    let names: Vec<_> = page
        .servers
        .iter()
        .map(|each| each["server"]["name"].as_str().expect("name"))
        .collect();
    assert_eq!(names, ["io.example/files", "io.example/mail"]);
    assert_eq!(page.next.as_deref(), Some("page2"));
    assert_eq!(page.to_value()["metadata"]["nextCursor"], "page2");

    let narrowed = mcp_page(&text, "MAIL sends").expect("a page");
    assert_eq!(narrowed.servers.len(), 1);

    let last = mcp_page("{\"servers\": []}", "").expect("a page");
    assert!(last.servers.is_empty() && last.next.is_none());
    for wrong in ["", "{}", "{\"servers\": {}}", "[]"] {
        assert!(mcp_page(wrong, "").is_err(), "{wrong}");
    }
}
