//! Where a tree is read from: the `git+` URI and the mapping of an AOS overlay source onto it, held to the vectors the app reads.

use serde_json::Value;

use super::{TreeSource, aos_to_uri, file_path, path_here};
use crate::profile::OverlaySource;

fn vectors() -> Value {
    let text = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/vectors/content_uri.json"
    ))
    .expect("the vectors are readable");
    serde_json::from_str(&text).expect("the vectors are JSON")
}

fn text(value: &Value, key: &str) -> String {
    value[key].as_str().unwrap_or_default().to_owned()
}

fn git(each: &Value) -> OverlaySource {
    OverlaySource::Git {
        repo: text(each, "repo"),
        reference: text(each, "ref"),
        path: text(each, "path"),
    }
}

#[test]
fn an_aos_source_is_written_as_its_uri() {
    for each in vectors()["aos"].as_array().expect("a list") {
        assert_eq!(
            aos_to_uri(&git(each)).as_deref(),
            Ok(text(each, "uri").as_str()),
            "{each}"
        );
    }
}

#[test]
fn a_repository_that_is_relative_is_refused_with_the_reason() {
    for each in vectors()["aos_refused"].as_array().expect("a list") {
        let why = aos_to_uri(&git(each)).expect_err("a relative repository has no address");
        assert!(why.contains("absolute path"), "{each}: {why}");
    }
}

#[test]
fn a_uri_is_read_as_the_place_it_names() {
    for each in vectors()["parse"].as_array().expect("a list") {
        let tree = TreeSource::parse(each["uri"].as_str().expect("a uri")).expect("a place");
        assert_eq!(tree.repo, text(each, "repo"), "{each}");
        assert_eq!(
            tree.reference,
            each["ref"].as_str().map(str::to_owned),
            "{each}"
        );
        assert_eq!(tree.path, text(each, "path"), "{each}");
    }
}

#[test]
fn a_uri_that_is_no_place_is_refused() {
    for each in vectors()["refused"].as_array().expect("a list") {
        let uri = each.as_str().expect("a uri");
        let why = TreeSource::parse(uri).expect_err(uri);
        assert!(!why.contains("secret"), "{uri}: {why}");
    }
}

#[test]
fn a_place_written_again_is_the_same_place() {
    for each in vectors()["parse"].as_array().expect("a list") {
        let tree = TreeSource::parse(each["uri"].as_str().expect("a uri")).expect("a place");
        assert_eq!(TreeSource::parse(&tree.uri()), Ok(tree));
    }
}

#[test]
fn a_folder_on_this_computer_is_a_file_uri() {
    let uri = aos_to_uri(&OverlaySource::Dir("/srv/overlays".into())).expect("a folder");
    assert_eq!(uri, "file:///srv/overlays");
    #[cfg(not(windows))]
    {
        assert_eq!(file_path(&uri), Some("/srv/overlays".into()));
        assert_eq!(
            file_path("file://localhost/srv/overlays"),
            Some("/srv/overlays".into())
        );
        assert_eq!(path_here("file:///srv/a%20b"), Some("/srv/a b".into()));
    }
    #[cfg(windows)]
    {
        assert_eq!(
            file_path("file:///C:/repos/a%20b"),
            Some("C:/repos/a b".into())
        );
        assert_eq!(
            file_path("file://localhost/C:/repos/a%20b"),
            Some("C:/repos/a b".into())
        );
        assert_eq!(path_here("file:///C:/srv/a%20b"), Some("C:/srv/a b".into()));
    }
    assert_eq!(file_path("https://example.org/x"), None);
    // A plain path is a place on this computer too, for whoever asks if a key may read it.
    for plain in ["/srv/list.json", "D:/lists/list.json"] {
        assert_eq!(file_path(plain), None);
        assert_eq!(path_here(plain), Some(plain.into()));
    }
    assert_eq!(path_here("hf://owner/name"), None);
    assert!(aos_to_uri(&OverlaySource::Dir("overlays".into())).is_err());
}

#[test]
fn a_folder_ending_in_bang_before_the_git_delimiter_stays_in_the_repository_address() {
    let http = TreeSource::parse("git+https://host/Yahoo!/r.git!/skills/pdf?ref=main")
        .expect("a git place");
    assert_eq!(http.repo, "https://host/Yahoo!/r.git");
    assert_eq!(http.path, "skills/pdf");
    assert_eq!(http.reference.as_deref(), Some("main"));

    let local =
        TreeSource::parse("git+file:///srv/Yahoo!/r.git!/folder").expect("a local git place");
    assert_eq!(local.repo, "file:///srv/Yahoo!/r.git");
    assert_eq!(local.path, "folder");
    assert_eq!(local.reference, None);
}

#[test]
fn an_unbracketed_ipv6_address_in_a_git_source_is_refused_and_a_bracketed_one_is_read() {
    let why = TreeSource::parse("git+https://::1/o/r.git").expect_err("no brackets");
    assert!(why.contains("brackets"), "{why}");

    let ok = TreeSource::parse("git+https://[::1]/o/r.git!/sub").expect("bracketed");
    assert_eq!(ok.repo, "https://[::1]/o/r.git");
    assert_eq!(ok.path, "sub");
}
