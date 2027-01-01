#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "tests name what they use from std"
)]

use super::*;

fn layer(kind: LayerKind, dir: Option<PathBuf>, text: &str) -> Layer {
    Layer::new(
        LayerId::new(kind, ""),
        dir,
        Profile::from_str(text, kind).expect("parses"),
    )
}

#[test]
fn a_literal_value_never_shows_in_debug_and_a_secret_never_shows_at_all() {
    let profile =
        Profile::from_str("[env.A]\nvalue = \"hunter2\"\n", LayerKind::User).expect("parses");
    assert!(!format!("{profile:?}").contains("hunter2"));
    let secret = Secret("hunter2".to_owned());
    assert!(!format!("{secret:?} {secret}").contains("hunter2"));
}

#[test]
fn references_resolve_only_when_asked_and_errors_never_quote_the_value() {
    let dir = crate::test_isolation::temp_dir()
        .join(format!("canoa-profile-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("a directory");
    std::fs::write(dir.join("token"), "file-secret\r\n").expect("a file");
    let effective = merge(&[layer(
        LayerKind::User,
        Some(dir.clone()),
        "[env.LITERAL]\nvalue = \"plain\"\n[env.FROM_ENV]\nfrom_env = \"CANOA_PROFILE_TEST\"\n[env.FROM_FILE]\nfrom_file = \"token\"\n",
    )]);
    let view = effective.view().to_string();
    assert!(
        !view.contains("file-secret") && !view.contains("env-secret"),
        "the view holds references only"
    );

    let lookup = |name: &str| (name == "CANOA_PROFILE_TEST").then(|| "env-secret".to_owned());
    let resolved = effective.environment(lookup).expect("resolves");
    let values: Vec<_> = resolved
        .iter()
        .map(|(name, value)| (name.as_str(), value.expose()))
        .collect();
    assert_eq!(
        values,
        [
            ("LITERAL", "plain"),
            ("FROM_ENV", "env-secret"),
            ("FROM_FILE", "file-secret")
        ]
    );

    let missing = effective
        .environment(|_| None)
        .expect_err("an unset variable");
    assert_eq!(missing.code(), "resolve");
    assert!(missing.to_string().contains("env.FROM_ENV"));
    std::fs::remove_dir_all(&dir).expect("cleaned");
}

#[test]
fn a_relative_file_in_a_layer_with_no_directory_does_not_resolve() {
    let effective = merge(&[layer(
        LayerKind::Session,
        None,
        "[env.A]\nfrom_file = \"token\"\n",
    )]);
    let error = effective.environment(|_| None).expect_err("no directory");
    assert_eq!(error.code(), "resolve");
}

#[test]
fn a_parse_error_has_a_position_and_no_text_from_the_document() {
    // A syntax error says where it stopped.
    let error = Profile::from_str("model = \"a\"\nsecret_key = hunter2\n", LayerKind::User)
        .expect_err("refused");
    let ProfileError::Parse { line, .. } = error else {
        panic!("a parse error");
    };
    assert_eq!(line, 2);
    assert!(!error.to_string().contains("hunter2") && !error.to_string().contains("secret_key"));
    // A key the profile does not have is told by the table that holds it.
    let error = Profile::from_str("model = \"a\"\nsecret_key = \"hunter2\"\n", LayerKind::User)
        .expect_err("refused");
    assert!(matches!(&error, ProfileError::Shape { key, .. } if key.is_empty()));
    assert_eq!(error.code(), "parse");
    assert!(!error.to_string().contains("hunter2") && !error.to_string().contains("secret_key"));
}

#[test]
fn a_slip_in_a_profile_is_told_by_its_place_and_the_key_it_was_near() {
    for (text, told) in [
        (
            "modle = \"a\"\n",
            "the profile: a setting a profile does not have; did you mean `model`?",
        ),
        (
            "[mcp.files]\ncomand = \"serve\"\n",
            "profile mcp.files: a setting a profile does not have; did you mean `command`?",
        ),
        (
            "[mcp.files]\ncommand = \"serve\"\nargs = \"hunter2\"\n",
            "profile mcp.files.args: expected a list, found text",
        ),
        (
            "[env]\n\"a \\u0007b\" = 3\n",
            "profile env: expected a table, found a number",
        ),
    ] {
        let error = Profile::from_str(text, LayerKind::User).expect_err("refused");
        assert_eq!(error.to_string(), told);
    }
}

#[test]
fn a_canoa_cfg_table_reads_as_a_document_does() {
    let table = guatiao_serde::text::toml::from_str(
        "model = \"m\"\n[skills.s]\npath = \"/abs\"\n",
        coqui_acp_api::guatiao::Alloc::rust(),
        guatiao_serde::Presentation::new(),
    )
    .expect("TOML");
    let table =
        <coqui_acp_api::guatiao::Map as coqui_acp_api::guatiao::FromValue>::from_value(&table)
            .expect("a table");
    let profile = Profile::from_table(table.clone(), LayerKind::User)
        .expect("a user layer takes an absolute path");
    assert_eq!(profile.model.as_deref(), Some("m"));
    let error = Profile::from_table(table, LayerKind::Overlay).expect_err("an overlay does not");
    assert_eq!(error.code(), "path");
}

#[test]
fn a_project_secret_file_is_read_only_inside_the_project_links_followed() {
    let root = crate::test_isolation::temp_dir()
        .join(format!("canoa-profile-link-{}", std::process::id()));
    let project = root.join("project");
    std::fs::create_dir_all(&project).expect("a directory");
    std::fs::write(project.join("token"), "inside\n").expect("a file");
    std::fs::write(root.join("outside"), "outside").expect("a file");
    let resolve = |name: &str| {
        let text = format!("[env.A]\nfrom_file = \"{name}\"\n");
        merge(&[layer(LayerKind::Project, Some(project.clone()), &text)]).environment(|_| None)
    };
    let inside = resolve("token").expect("inside the project");
    assert_eq!(inside[0].1.expose(), "inside");

    #[cfg(unix)]
    let linked = std::os::unix::fs::symlink(root.join("outside"), project.join("escape"));
    #[cfg(windows)]
    let linked = std::os::windows::fs::symlink_file(root.join("outside"), project.join("escape"));
    if linked.is_ok() {
        let error = resolve("escape").expect_err("a link out of the project");
        assert_eq!(error.code(), "resolve");
    } else {
        eprintln!("this account cannot make links: the escape is not tried");
    }
    std::fs::remove_dir_all(&root).expect("cleaned");
}

#[test]
fn a_secret_file_over_the_limit_or_not_a_file_does_not_resolve() {
    let dir =
        crate::test_isolation::temp_dir().join(format!("canoa-profile-big-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("a-directory")).expect("a directory");
    let limit = usize::try_from(MAX_SECRET_FILE).expect("fits");
    std::fs::write(dir.join("big"), vec![b'x'; limit + 1]).expect("a file");
    std::fs::write(dir.join("fits"), vec![b'x'; limit]).expect("a file");
    for (name, ok) in [("big", false), ("a-directory", false), ("fits", true)] {
        let text = format!("[env.A]\nfrom_file = \"{name}\"\n");
        let resolved =
            merge(&[layer(LayerKind::User, Some(dir.clone()), &text)]).environment(|_| None);
        assert_eq!(resolved.is_ok(), ok, "{name}");
    }
    std::fs::remove_dir_all(&dir).expect("cleaned");
}

#[test]
fn the_agent_is_found_on_the_hosts_path_and_never_in_a_directory_a_profile_puts_first() {
    use std::ffi::OsStr;
    let root =
        crate::test_isolation::temp_dir().join(format!("canoa-own-path-{}", std::process::id()));
    let (own, overlay) = (root.join("own"), root.join("overlay"));
    let file = if cfg!(windows) { "agent.exe" } else { "agent" };
    for directory in [&own, &overlay] {
        std::fs::create_dir_all(directory).expect("a directory");
        let path = directory.join(file);
        std::fs::write(&path, "").expect("a program");
        #[cfg(unix)]
        std::fs::set_permissions(&path, std::os::unix::fs::PermissionsExt::from_mode(0o755))
            .expect("executable");
    }
    let found = launch::found_on_own_path(OsStr::new("agent"), own.as_os_str(), ".EXE");
    assert_eq!(PathBuf::from(found), own.join(file));
    // A name with a directory, and one nothing here finds, stay as given.
    let with_directory = overlay.join(file).into_os_string();
    assert_eq!(
        launch::found_on_own_path(&with_directory, own.as_os_str(), ".EXE"),
        with_directory
    );
    assert_eq!(
        launch::found_on_own_path(OsStr::new("absent"), own.as_os_str(), ".EXE"),
        OsStr::new("absent")
    );
    assert!(launch::sets_path(
        [OsStr::new("HOME"), OsStr::new("Path")].into_iter()
    ));
    assert!(!launch::sets_path([OsStr::new("HOME")].into_iter()));
    let _ = std::fs::remove_dir_all(&root);
}
