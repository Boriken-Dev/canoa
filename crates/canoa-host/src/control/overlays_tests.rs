use std::path::{Path, PathBuf};
use std::process::Command;

use super::files::{Files, UploadLimits};
use super::overlays::{OverlayLimits, Overlays};
use super::*;

pub(super) fn dir(name: &str) -> PathBuf {
    static NEXT: core::sync::atomic::AtomicUsize = core::sync::atomic::AtomicUsize::new(0);
    let n = NEXT.fetch_add(1, Ordering::SeqCst);
    let dir = crate::test_isolation::temp_dir()
        .join(format!("canoa-ov-{name}-{}-{n}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("directory");
    // Where the path is written the way git and the source string name it.
    fs::canonicalize(&dir)
        .map(|resolved| {
            let text = resolved.to_string_lossy().into_owned();
            PathBuf::from(text.strip_prefix(r"\\?\").unwrap_or(&text))
        })
        .expect("resolves")
}

pub(super) fn git(repo: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .arg("-C")
        .arg(repo)
        .args([
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@example.com",
            "-c",
            "commit.gpgsign=false",
        ])
        .args(["-c", "core.autocrlf=false", "-c", "init.defaultBranch=main"])
        .args(args)
        .output()
        .expect("git runs");
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).trim().to_owned()
}

/// A repository on `main` holding `files`, committed.
pub(super) fn repo(root: &Path, name: &str, files: &[(&str, &str)]) -> PathBuf {
    let repo = root.join(name);
    fs::create_dir_all(&repo).expect("repo");
    git(&repo, &["init", "--quiet", "-b", "main"]);
    change(&repo, files, "first");
    repo
}

pub(super) fn change(repo: &Path, files: &[(&str, &str)], message: &str) {
    for (path, text) in files {
        let file = repo.join(path);
        fs::create_dir_all(file.parent().expect("parent")).expect("dirs");
        fs::write(file, text).expect("file");
    }
    git(repo, &["add", "-A"]);
    git(repo, &["commit", "--quiet", "-m", message]);
}

/// The source for `repo`'s `main`, naming the folder `path` in it: what `overlay/check` and `catalog/fetch` are given.
pub(super) fn source(repo: &Path, path: &str) -> Value {
    let text = repo.to_string_lossy().replace('\\', "/");
    let url = if text.starts_with('/') {
        format!("file://{text}")
    } else {
        format!("file:///{text}")
    };
    json!({"repo": url, "ref": "main", "path": path})
}

/// `base` with the members of `add`.
fn plus(mut base: Value, add: Value) -> Value {
    if let (Some(base), Some(add)) = (base.as_object_mut(), add.as_object()) {
        base.extend(add.clone());
    }
    base
}

struct Setup {
    tmp: PathBuf,
    control: Control,
    overlays: PathBuf,
}

fn setup(grants_home: Option<&Path>, limits: OverlayLimits) -> Setup {
    setup_with(grants_home, Vec::new(), None, limits)
}

fn setup_with(
    grants_home: Option<&Path>,
    roots: Vec<EntryRoots>,
    config: Option<PathBuf>,
    limits: OverlayLimits,
) -> Setup {
    let tmp = dir("setup");
    let overlays = tmp.join("cfg").join("overlays");
    let control = Control::open(
        None,
        DEFAULT_MAX_RECORDS,
        DEFAULT_MAX_RECORD_BYTES,
        Vec::new(),
    )
    .expect("opens")
    .with_files(Files::new(
        grants_home.map(Path::to_path_buf),
        roots,
        config,
        None,
        UploadLimits::default(),
    ))
    .with_overlays(Overlays::new(Some(overlays.clone()), limits));
    Setup {
        tmp,
        control,
        overlays,
    }
}

pub(super) fn ask(control: &Control, caller: &Caller, method: &str, params: Value) -> Value {
    let line =
        serde_json::to_vec(&json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params}))
            .expect("encodes");
    serde_json::from_slice(&control.handle(caller, &line).expect("answered")).expect("JSON")
}

pub(super) fn key(id: &str, grants: &[Grant]) -> Caller {
    Caller::Peer {
        id: id.to_owned(),
        grants: grants.iter().copied().collect(),
        own: false,
    }
}

const BOTH: [Grant; 2] = [Grant::OverlayRead, Grant::OverlayWrite];

fn check(s: &Setup, who: &Caller, name: &str, source: &Value) -> Value {
    ask(
        &s.control,
        who,
        "overlay/check",
        plus(json!({"name": name}), source.clone()),
    )
}

fn installed_digest(dir: &Path) -> String {
    coqui_aos::tree_digest(&coqui_aos::StdFs, dir, &coqui_aos::Settings::default())
        .expect("digest")
        .digest
        .to_string()
}

#[test]
fn an_overlay_is_checked_installed_with_the_digest_of_what_was_written_and_listed() {
    let s = setup(None, OverlayLimits::default());
    let upstream = repo(
        &s.tmp,
        "up",
        &[
            ("team/OVERLAY.md", "# team\n"),
            ("team/context/a.md", "alpha\n"),
            ("team/node_modules/x/index.js", "skipped\n"),
            ("other/ignored.txt", "not this overlay\n"),
        ],
    );
    let who = Caller::Owner;
    let checked = check(&s, &who, "team", &source(&upstream, "team"));
    let result = &checked["result"];
    assert!(
        result["token"]
            .as_str()
            .is_some_and(|t| t.starts_with("ov-")),
        "{checked}"
    );
    let files: Vec<&String> = result["files"].as_object().expect("files").keys().collect();
    assert_eq!(files, ["OVERLAY.md", "context/a.md"], "{checked}");
    assert_eq!(result["skipped"], json!(["node_modules/x/index.js"]));
    assert_eq!(result["added"], json!(["OVERLAY.md", "context/a.md"]));
    assert_eq!(result["manifest"], "# team\n");
    assert_eq!(result["from"], Value::Null);
    // Checking installs nothing.
    assert!(!s.overlays.join("team").exists());

    let applied = ask(
        &s.control,
        &who,
        "overlay/apply",
        json!({"token": result["token"], "catalog": "mine"}),
    );
    assert_eq!(applied["result"]["digest"], result["digest"], "{applied}");
    assert_eq!(
        fs::read_to_string(s.overlays.join("team/context/a.md")).expect("file"),
        "alpha\n"
    );
    assert!(!s.overlays.join("team/node_modules").exists());
    // The digest in the record is the digest of the folder as written.
    assert_eq!(installed_digest(&s.overlays.join("team")), result["digest"]);
    let listed = ask(&s.control, &who, "overlay/installed", json!({}));
    assert_eq!(
        listed["result"]["overlays"]["team"]["catalog"], "mine",
        "{listed}"
    );
    assert_eq!(
        listed["result"]["overlays"]["team"]["commit"],
        result["commit"]
    );
    // A plan is used once.
    let again = ask(
        &s.control,
        &who,
        "overlay/apply",
        json!({"token": result["token"]}),
    );
    assert_eq!(again["error"]["code"], REFUSED, "{again}");

    // An update shows what changed and replaces the folder whole.
    change(
        &upstream,
        &[
            ("team/context/a.md", "beta\n"),
            ("team/context/b.md", "new\n"),
        ],
        "second",
    );
    fs::remove_file(upstream.join("team/OVERLAY.md")).expect("removed");
    fs::write(upstream.join("team/OVERLAY.md"), "# team 2\n").expect("rewritten");
    git(&upstream, &["add", "-A"]);
    git(&upstream, &["commit", "--quiet", "-m", "third"]);
    let next = check(&s, &who, "team", &source(&upstream, "team"));
    assert_eq!(
        next["result"]["changed"],
        json!(["OVERLAY.md", "context/a.md"]),
        "{next}"
    );
    assert_eq!(next["result"]["added"], json!(["context/b.md"]));
    assert_eq!(next["result"]["from"], result["commit"]);
    fs::write(s.overlays.join("team/edited-by-hand.md"), "mine").expect("edit");
    let applied = ask(
        &s.control,
        &who,
        "overlay/apply",
        json!({"token": next["result"]["token"]}),
    );
    assert!(applied["result"].is_object(), "{applied}");
    assert!(
        !s.overlays.join("team/edited-by-hand.md").exists(),
        "the folder is replaced whole"
    );
    assert_eq!(
        fs::read_to_string(s.overlays.join("team/context/b.md")).expect("file"),
        "new\n"
    );
    // The catalog a store installed it from is kept by the same source.
    let listed = ask(
        &s.control,
        &who,
        "overlay/installed",
        json!({"name": "team"}),
    );
    assert_eq!(
        listed["result"]["overlays"]["team"]["catalog"], "mine",
        "{listed}"
    );

    // What a check holds is readable to show what it would do.
    let again = check(&s, &who, "team", &source(&upstream, "team"));
    let read = ask(
        &s.control,
        &who,
        "overlay/read",
        json!({"token": again["result"]["token"]}),
    );
    assert_eq!(
        read["result"]["files"]["context/b.md"],
        data_encoding::BASE64.encode(b"new\n"),
        "{read}"
    );

    let removed = ask(&s.control, &who, "overlay/remove", json!({"name": "team"}));
    assert_eq!(removed["result"], json!({"removed": true}));
    assert!(!s.overlays.join("team").exists() && !s.overlays.join("team.json").exists());
    let listed = ask(&s.control, &who, "overlay/installed", json!({}));
    assert_eq!(listed["result"]["overlays"], json!({}), "{listed}");
    let _ = fs::remove_dir_all(s.tmp);
}

#[test]
fn a_pin_that_is_not_the_trees_digest_installs_nothing() {
    let s = setup(None, OverlayLimits::default());
    let upstream = repo(&s.tmp, "up", &[("OVERLAY.md", "x\n")]);
    let who = Caller::Owner;
    let wrong = format!("sha256:{}", "0".repeat(64));
    let refused = ask(
        &s.control,
        &who,
        "overlay/check",
        plus(json!({"name": "o", "pin": wrong}), source(&upstream, "")),
    );
    assert_eq!(refused["error"]["code"], REFUSED, "{refused}");
    assert!(
        refused["error"]["message"]
            .as_str()
            .is_some_and(|m| m.contains("nothing was installed"))
    );
    assert!(!s.overlays.join("o").exists());
    let right = check(&s, &who, "o", &source(&upstream, ""));
    let pinned = ask(
        &s.control,
        &who,
        "overlay/check",
        plus(
            json!({"name": "o", "pin": right["result"]["digest"]}),
            source(&upstream, ""),
        ),
    );
    assert!(pinned["result"]["token"].is_string(), "{pinned}");
    let bad = ask(
        &s.control,
        &who,
        "overlay/check",
        plus(json!({"name": "o", "pin": "nope"}), source(&upstream, "")),
    );
    assert_eq!(bad["error"]["code"], BAD_PARAMS, "{bad}");
    let _ = fs::remove_dir_all(s.tmp);
}

#[test]
fn a_source_that_cannot_be_an_overlay_is_refused_whole() {
    let s = setup(None, OverlayLimits::default());
    let who = Caller::Owner;
    // A link, planted without a checkout that could refuse it.
    let linked = repo(&s.tmp, "linked", &[("OVERLAY.md", "x\n")]);
    let target = {
        std::fs::write(linked.join("t.txt"), "../outside").expect("t");
        git(&linked, &["hash-object", "-w", "t.txt"])
    };
    git(
        &linked,
        &[
            "update-index",
            "--add",
            "--cacheinfo",
            &format!("120000,{target},link"),
        ],
    );
    git(&linked, &["commit", "--quiet", "-m", "link"]);
    let answer = check(&s, &who, "linked", &source(&linked, ""));
    assert!(
        answer["error"]["message"]
            .as_str()
            .is_some_and(|m| m.contains("link or a submodule")),
        "{answer}"
    );
    // Two names a case-folding file system would merge.
    let folded = repo(&s.tmp, "folded", &[("OVERLAY.md", "x\n")]);
    let one = git(&folded, &["hash-object", "-w", "OVERLAY.md"]);
    git(
        &folded,
        &[
            "update-index",
            "--add",
            "--cacheinfo",
            &format!("100644,{one},overlay.md"),
        ],
    );
    git(&folded, &["commit", "--quiet", "-m", "case"]);
    let answer = check(&s, &who, "folded", &source(&folded, ""));
    assert!(
        answer["error"]["message"]
            .as_str()
            .is_some_and(|m| m.contains("differ only in case")),
        "{answer}"
    );
    // Nothing at the path.
    let empty = repo(&s.tmp, "empty", &[("OVERLAY.md", "x\n")]);
    let answer = check(&s, &who, "empty", &source(&empty, "missing"));
    assert_eq!(answer["error"]["code"], REFUSED, "{answer}");
    // No branch of that name.
    let answer = ask(
        &s.control,
        &who,
        "overlay/check",
        plus(
            json!({"name": "empty"}),
            json!({"repo": source(&empty, "")["repo"], "ref": "nothere", "path": ""}),
        ),
    );
    assert!(
        answer["error"]["message"]
            .as_str()
            .is_some_and(|m| m.contains("no branch or tag")),
        "{answer}"
    );
    assert!(!s.overlays.join("linked").exists() && !s.overlays.join("folded").exists());
    let _ = fs::remove_dir_all(s.tmp);
}

#[test]
fn an_overlay_is_held_to_its_limits() {
    let s = setup(
        None,
        OverlayLimits {
            files: 2,
            bytes: 10,
            ..OverlayLimits::default()
        },
    );
    let who = Caller::Owner;
    let many = repo(&s.tmp, "many", &[("a", "1"), ("b", "2"), ("c", "3")]);
    let answer = check(&s, &who, "many", &source(&many, ""));
    assert!(
        answer["error"]["message"]
            .as_str()
            .is_some_and(|m| m.contains("more than 2 files")),
        "{answer}"
    );
    let big = repo(&s.tmp, "big", &[("a", "0123456789ABC")]);
    let answer = check(&s, &who, "big", &source(&big, ""));
    assert!(
        answer["error"]["message"]
            .as_str()
            .is_some_and(|m| m.contains("more than 10 bytes")),
        "{answer}"
    );
    let _ = fs::remove_dir_all(s.tmp);
}

#[test]
fn a_plan_is_its_keys_alone_and_each_method_needs_its_grant() {
    let s = setup(None, OverlayLimits::default());
    let upstream = repo(&s.tmp, "up", &[("OVERLAY.md", "x\n")]);
    let owner_of_plan = Caller::Owner;
    let checked = check(&s, &owner_of_plan, "o", &source(&upstream, ""));
    let token = checked["result"]["token"].clone();
    // Another key holding the grants cannot spend it, nor read it.
    let other = key("sha256:bb", &BOTH);
    for method in ["overlay/apply", "overlay/read"] {
        let answer = ask(&s.control, &other, method, json!({"token": token}));
        assert_eq!(answer["error"]["code"], REFUSED, "{method}: {answer}");
    }
    assert!(!s.overlays.join("o").exists());
    // A key with neither grant gets nothing; one with read cannot fetch or install.
    let nothing = key("sha256:aa", &[Grant::LedgerRead]);
    let reader = key("sha256:cc", &[Grant::OverlayRead]);
    for (who, method, params) in [
        (&nothing, "overlay/installed", json!({})),
        (&nothing, "catalog/read", json!({})),
        (
            &reader,
            "overlay/check",
            plus(json!({"name": "o"}), source(&upstream, "")),
        ),
        (&reader, "overlay/apply", json!({"token": token})),
        (&reader, "overlay/remove", json!({"name": "o"})),
        (&reader, "overlay/discard", json!({"name": "o"})),
        (
            &reader,
            "catalog/fetch",
            plus(json!({"label": "c"}), source(&upstream, "")),
        ),
        (&reader, "catalog/remove", json!({"label": "c"})),
    ] {
        let answer = ask(&s.control, who, method, params);
        assert_eq!(answer["error"]["code"], DENIED, "{method}: {answer}");
    }
    let listed = ask(&s.control, &reader, "overlay/installed", json!({}));
    assert_eq!(listed["result"]["overlays"], json!({}));
    let _ = fs::remove_dir_all(s.tmp);
}

#[test]
fn a_key_names_a_source_on_this_computer_only_under_a_working_root_and_with_the_folders_grant() {
    let tmp = dir("places");
    let home = tmp.join("home");
    let work = home.join("work");
    fs::create_dir_all(&work).expect("work");
    let inside = repo(&work, "mine", &[("OVERLAY.md", "x\n")]);
    let in_home = repo(&home, "elsewhere", &[("OVERLAY.md", "secret\n")]);
    let outside = repo(&tmp, "private", &[("OVERLAY.md", "secret\n")]);
    let cfg = home.join("cfg");
    let kept = repo(&cfg, "overlays", &[("OVERLAY.md", "kept\n")]);
    let roots = vec![EntryRoots {
        peers: None,
        roots: vec![work.clone(), cfg.clone()],
    }];
    let s = setup_with(
        Some(&home),
        roots,
        Some(cfg.join("canoa.cfg")),
        OverlayLimits::default(),
    );
    let who = key(
        "sha256:aa",
        &[Grant::OverlayRead, Grant::OverlayWrite, Grant::Folders],
    );
    let allowed = check(&s, &who, "mine", &source(&inside, ""));
    assert!(allowed["result"]["token"].is_string(), "{allowed}");
    // Not the home, though it may be browsed; not outside; not the folder the host keeps its overlays in, even as a working root.
    for (name, repo) in [("home", &in_home), ("private", &outside), ("kept", &kept)] {
        let denied = check(&s, &who, name, &source(repo, ""));
        assert_eq!(denied["error"]["code"], REFUSED, "{name}: {denied}");
        assert!(
            denied["error"]["message"]
                .as_str()
                .is_some_and(|m| m.contains("must be in a folder"))
        );
    }
    let denied = ask(
        &s.control,
        &who,
        "catalog/fetch",
        plus(json!({"label": "c"}), source(&in_home, "")),
    );
    assert_eq!(denied["error"]["code"], REFUSED, "{denied}");
    // Without the folders grant, a working root is not enough.
    let blind = key("sha256:bb", &BOTH);
    let denied = check(&s, &blind, "mine2", &source(&inside, ""));
    assert_eq!(denied["error"]["code"], REFUSED, "{denied}");
    // A network share is a place on this computer like any other: a key reaches it only under a working root, and none has one.
    for repo in ["file:////attacker/share/x", "file://///attacker/share"] {
        let denied = check(
            &s,
            &who,
            "unc",
            &json!({"repo": repo, "ref": "main", "path": ""}),
        );
        assert_eq!(denied["error"]["code"], REFUSED, "{repo}: {denied}");
        assert!(
            denied["error"]["message"]
                .as_str()
                .is_some_and(|m| m.contains("must be in a folder")),
            "{repo}: {denied}"
        );
        let denied = ask(
            &s.control,
            &who,
            "catalog/fetch",
            json!({"label": "unc", "repo": repo, "ref": "main", "path": ""}),
        );
        assert_eq!(denied["error"]["code"], REFUSED, "{repo}: {denied}");
    }
    // A folder that is no repository is no source, though a sibling `<folder>.git` would be found by git beside it.
    git(&home, &["init", "--quiet", "--bare", "work.git"]);
    let denied = check(&s, &who, "sibling", &source(&work, ""));
    assert_eq!(denied["error"]["code"], REFUSED, "{denied}");
    // A working tree whose `.git` is a file points elsewhere, so it is no source.
    let linked = repo(&work, "linked", &[("OVERLAY.md", "x\n")]);
    fs::remove_dir_all(linked.join(".git")).expect("no git dir");
    fs::write(
        linked.join(".git"),
        format!("gitdir: {}\n", in_home.join(".git").display()),
    )
    .expect("a gitfile");
    let denied = check(&s, &who, "linked", &source(&linked, ""));
    assert_eq!(denied["error"]["code"], REFUSED, "{denied}");
    // The person running the host names any.
    let owner = check(&s, &Caller::Owner, "private", &source(&outside, ""));
    assert!(owner["result"]["token"].is_string(), "{owner}");
    // The person running the host names a share as the file explorer opens one: here this machine's administrative share.
    #[cfg(windows)]
    {
        let text = outside.to_string_lossy().into_owned();
        let (drive, rest) = text.split_at(2);
        let shared = PathBuf::from(format!(r"\\localhost\{}${rest}", &drive[..1]));
        if shared.is_dir() {
            let owner = check(&s, &Caller::Owner, "shared", &source(&shared, ""));
            assert!(owner["result"]["token"].is_string(), "{owner}");
        }
    }
    let _ = fs::remove_dir_all(tmp);
    let _ = fs::remove_dir_all(s.tmp);
}

#[test]
fn a_catalog_is_fetched_and_its_files_read_literally_within_a_size() {
    let s = setup(None, OverlayLimits::default());
    let upstream = repo(
        &s.tmp,
        "cat",
        &[
            ("catalog.toml", "[overlays]\nteam = \"x\"\n"),
            ("icons/team.png", "0123456789"),
            ("sub/dir/f.txt", "f"),
        ],
    );
    let who = Caller::Owner;
    let fetched = ask(
        &s.control,
        &who,
        "catalog/fetch",
        plus(json!({"label": "main"}), source(&upstream, "catalog.toml")),
    );
    let commit = fetched["result"]["commit"]
        .as_str()
        .expect("a commit")
        .to_owned();
    assert_eq!(commit, git(&upstream, &["rev-parse", "HEAD"]));
    let read = ask(
        &s.control,
        &who,
        "catalog/read",
        json!({"label": "main", "commit": commit, "maxBytes": 5,
               "paths": ["catalog.toml", "icons/team.png", "sub/dir", "missing.txt", "../x", "sub/dir/f.txt"]}),
    );
    let files = &read["result"]["files"];
    assert_eq!(files["catalog.toml"]["size"], 22, "{read}");
    assert_eq!(
        files["icons/team.png"],
        json!({"size": 10}),
        "over the size: no data"
    );
    assert_eq!(
        files["sub/dir/f.txt"]["data"],
        data_encoding::BASE64.encode(b"f")
    );
    for none in ["sub/dir", "missing.txt", "../x"] {
        assert_eq!(files[none], Value::Null, "{none}: {read}");
    }
    // A commit that is not a whole id is refused before git is asked.
    let bad = ask(
        &s.control,
        &who,
        "catalog/read",
        json!({"label": "main", "commit": "HEAD", "paths": []}),
    );
    assert_eq!(bad["error"]["code"], BAD_PARAMS, "{bad}");
    let gone = ask(&s.control, &who, "catalog/remove", json!({"label": "main"}));
    assert_eq!(gone["result"], json!({"removed": true}));
    assert!(!s.overlays.join(".catalogs").join("main.git").exists());
    let _ = fs::remove_dir_all(s.tmp);
}

#[test]
fn a_directory_of_overlays_lists_its_subdirectories() {
    let s = setup(None, OverlayLimits::default());
    let upstream = repo(
        &s.tmp,
        "dir",
        &[
            ("overlays/alpha/OVERLAY.md", "a"),
            ("overlays/beta/overlay.cfg", "name = \"beta\""),
            ("overlays/README.md", "stray"),
            ("lonely.txt", "x"),
        ],
    );
    let who = Caller::Owner;
    let fetched = ask(
        &s.control,
        &who,
        "catalog/fetch",
        plus(json!({"label": "main"}), source(&upstream, "overlays")),
    );
    let commit = fetched["result"]["commit"]
        .as_str()
        .expect("a commit")
        .to_owned();
    let listed = |path: &str| {
        let read = ask(
            &s.control,
            &who,
            "catalog/read",
            json!({"label": "main", "commit": commit, "paths": [], "list": path}),
        );
        read["result"]["directories"].clone()
    };
    assert_eq!(listed("overlays"), json!(["alpha", "beta"]));
    assert_eq!(listed("overlays/"), json!(["alpha", "beta"]));
    assert_eq!(listed(""), json!(["overlays"]));
    assert_eq!(listed("lonely.txt"), Value::Null, "a file is no directory");
    assert_eq!(listed("missing"), Value::Null);
    assert_eq!(listed("../x"), Value::Null);
    // Nothing is asked for: no `directories` key.
    let plain = ask(
        &s.control,
        &who,
        "catalog/read",
        json!({"label": "main", "commit": commit, "paths": []}),
    );
    assert!(plain["result"].get("directories").is_none(), "{plain}");
    let _ = fs::remove_dir_all(s.tmp);
}

#[test]
fn a_check_that_was_not_installed_is_discarded_and_an_install_is_kept() {
    let s = setup(None, OverlayLimits::default());
    let upstream = repo(&s.tmp, "up", &[("OVERLAY.md", "x\n")]);
    let who = Caller::Owner;
    let checked = check(&s, &who, "o", &source(&upstream, ""));
    ask(&s.control, &who, "overlay/discard", json!({"name": "o"}));
    let gone = ask(
        &s.control,
        &who,
        "overlay/apply",
        json!({"token": checked["result"]["token"]}),
    );
    assert!(
        gone["error"].is_object(),
        "a discarded check cannot be applied: {gone}"
    );
    let checked = check(&s, &who, "o", &source(&upstream, ""));
    ask(
        &s.control,
        &who,
        "overlay/apply",
        json!({"token": checked["result"]["token"]}),
    );
    ask(&s.control, &who, "overlay/discard", json!({"name": "o"}));
    assert!(
        s.overlays.join("o").join("OVERLAY.md").exists(),
        "an installed overlay stays"
    );
    // Names that are not names.
    for name in ["", "../x", "a b", "CON", &"x".repeat(65)] {
        let answer = ask(&s.control, &who, "overlay/remove", json!({"name": name}));
        assert_eq!(answer["error"]["code"], BAD_PARAMS, "{name}: {answer}");
    }
    let _ = fs::remove_dir_all(s.tmp);
}

#[test]
fn a_host_with_no_canoa_cfg_keeps_no_overlays() {
    let control = Control::open(
        None,
        DEFAULT_MAX_RECORDS,
        DEFAULT_MAX_RECORD_BYTES,
        Vec::new(),
    )
    .expect("opens");
    for method in ["overlay/installed", "overlay/remove"] {
        let answer = ask(&control, &Caller::Owner, method, json!({"name": "o"}));
        assert_eq!(answer["error"]["code"], REFUSED, "{method}: {answer}");
    }
}

#[test]
fn a_repository_around_the_overlays_folder_supplies_no_configuration() {
    let s = setup(None, OverlayLimits::default());
    let upstream = repo(&s.tmp, "up", &[("OVERLAY.md", "x\n")]);
    // An enclosing repository whose configuration would send every file:// fetch nowhere.
    let outer = dir("outer");
    git(&outer, &["init", "--quiet"]);
    git(
        &outer,
        &[
            "config",
            "url.file:///nonexistent-canoa/.insteadOf",
            "file://",
        ],
    );
    let inside = Overlays::new(
        Some(outer.join("cfg").join("overlays")),
        OverlayLimits::default(),
    );
    let control = Control::open(
        None,
        DEFAULT_MAX_RECORDS,
        DEFAULT_MAX_RECORD_BYTES,
        Vec::new(),
    )
    .expect("opens")
    .with_overlays(inside);
    let answer = ask(
        &control,
        &Caller::Owner,
        "overlay/check",
        plus(json!({"name": "o"}), source(&upstream, "")),
    );
    assert!(answer["result"]["token"].is_string(), "{answer}");
    let _ = fs::remove_dir_all(outer);
    let _ = fs::remove_dir_all(s.tmp);
}

#[test]
fn a_batch_of_entries_is_read_here_and_one_that_cannot_be_read_is_noted_against_it() {
    let s = setup(None, OverlayLimits::default());
    let overlay = repo(
        &s.tmp,
        "ov",
        &[
            (
                "overlay.cfg",
                "name = \"ov\"\nrequires = [\"lint\"]\n[about]\nsummary = \"s\"\n[knowledge]\nserve = true\n[[mcp.servers]]\nname = \"tracker\"\ntransport = \"stdio\"\ncommand = \"tracker-mcp\"\n",
            ),
            ("rules/style.md", "Use tabs.\n"),
            ("lib/python/requirements.txt", "requests==2.0\n"),
            (
                "skills/one/SKILL.md",
                "---\ndescription: Does one\n---\nbody\n",
            ),
            ("bin/tool.sh", "#!/bin/sh\n"),
            ("env.sh", "echo\n"),
            ("surfaces/panel.json", "{\"messages\": []}"),
            ("catalogs/mine.json", "{\"catalogId\": \"urn:ov\"}"),
            ("surfaces/notes.txt", "not a view"),
            ("surfaces/deep/inner.json", "{}"),
        ],
    );
    let plain = repo(
        &s.tmp,
        "plain",
        &[("tidy/SKILL.md", "---\ndescription: Tidies\n---\nx\n")],
    );
    let skill = repo(
        &s.tmp,
        "sk",
        &[("SKILL.md", "---\ndescription: A skill\n---\nx\n")],
    );
    let entry = |id: &str, kind: &str, name: &str, from: &Path| {
        let mut entry = source(from, "");
        entry["id"] = json!(id);
        entry["kind"] = json!(kind);
        entry["name"] = json!(name);
        entry
    };
    let missing = {
        let mut entry = source(&s.tmp.join("nowhere"), "");
        entry["id"] = json!("gone");
        entry["kind"] = json!("overlay");
        entry["name"] = json!("gone");
        entry
    };
    let who = Caller::Owner;
    let answer = ask(
        &s.control,
        &who,
        "store/read_ahead",
        json!({"os": "linux", "entries": [
            entry("a", "overlay", "ov", &overlay),
            entry("b", "overlay", "plain", &plain),
            entry("c", "skill", "sk", &skill),
            missing,
        ]}),
    );
    let got = &answer["result"]["entries"];
    assert_eq!(got["a"]["contents"]["skills"][0]["name"], "one", "{answer}");
    assert_eq!(got["a"]["contents"]["skills"][0]["description"], "Does one");
    assert_eq!(got["a"]["contents"]["bin"], json!(["tool.sh"]));
    assert_eq!(got["a"]["contents"]["env_scripts"], json!(["env.sh"]));
    // Its views and their catalogs are relayed for the app to read: top-level JSON files of the two folders, nothing else.
    assert_eq!(
        got["a"]["contents"]["views"],
        json!([
            {"path": "catalogs/mine.json", "text": "{\"catalogId\": \"urn:ov\"}"},
            {"path": "surfaces/panel.json", "text": "{\"messages\": []}"},
        ]),
        "{answer}"
    );
    assert_eq!(got["b"]["contents"]["views"], json!([]), "{answer}");
    assert_eq!(got["a"]["contents"]["generated"], false);
    assert_eq!(got["a"]["contents"]["rules"], json!(["rules/style.md"]));
    assert_eq!(
        got["a"]["contents"]["knowledge"],
        json!([{"path": "rules/style.md", "served": true}])
    );
    assert_eq!(
        got["a"]["contents"]["mcp_servers"],
        json!(["tracker (stdio)"])
    );
    assert_eq!(
        got["a"]["contents"]["requirements"],
        json!(["overlay lint", "python: lib/python/requirements.txt"])
    );
    // What installing it would run is listed for the person to read first.
    let prepares = got["a"]["contents"]["prepares"]
        .as_array()
        .expect("prepares");
    assert_eq!(prepares.len(), 1, "{answer}");
    assert!(
        prepares[0]
            .as_str()
            .expect("a line")
            .starts_with("dependencies: lib/python/requirements.txt (pip install, not pinned"),
        "{}",
        prepares[0]
    );
    assert!(got["b"]["contents"].get("prepares").is_none(), "{answer}");
    assert!(
        got["a"]["contents"]["digest"]
            .as_str()
            .is_some_and(|digest| digest.starts_with("sha256:"))
    );
    assert_eq!(
        got["b"]["contents"]["generated"], true,
        "no manifest: generated"
    );
    assert_eq!(got["b"]["contents"]["skills"][0]["name"], "tidy");
    assert!(got["b"]["contents"]["manifest"].is_string());
    assert_eq!(got["c"]["contents"]["skills"][0]["description"], "A skill");
    assert!(got["gone"]["problem"].is_string(), "{answer}");
    assert!(
        !s.overlays.join(".cache").join("ov.git").exists(),
        "nothing is kept for what was only read"
    );
    let key = key("k", &[Grant::OverlayRead]);
    let refused = ask(&s.control, &key, "store/read_ahead", json!({"entries": []}));
    assert_eq!(refused["error"]["code"], DENIED);
    let _ = fs::remove_dir_all(s.tmp);
}

/// `git mktree` over `lines`, which git's own index would refuse for a name like `.git`: the tree's id.
fn mktree(repo: &Path, lines: &str) -> String {
    piped(repo, &["mktree"], lines)
}

fn hash_blob(repo: &Path, text: &str) -> String {
    piped(repo, &["hash-object", "-w", "--stdin"], text)
}

fn piped(repo: &Path, args: &[&str], input: &str) -> String {
    use std::io::Write;
    let mut child = Command::new("git")
        .arg("-C")
        .arg(repo)
        .args(args)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .expect("git runs");
    child
        .stdin
        .take()
        .expect("stdin")
        .write_all(input.as_bytes())
        .expect("written");
    let out = child.wait_with_output().expect("git ends");
    assert!(out.status.success(), "git {args:?} failed");
    String::from_utf8_lossy(&out.stdout).trim().to_owned()
}

/// The tree of `files` (`a/b` nests), written to `repo`'s objects without a checkout or the index's name rules.
fn crafted_tree(repo: &Path, files: &[(&str, &str)]) -> String {
    let mut lines = String::new();
    let mut seen: Vec<&str> = Vec::new();
    for (path, text) in files {
        match path.split_once('/') {
            None => {
                let blob = hash_blob(repo, text);
                lines.push_str(&format!("100644 blob {blob}\t{path}\n"));
            }
            Some((head, _)) if !seen.contains(&head) => {
                seen.push(head);
                let below: Vec<(&str, &str)> = files
                    .iter()
                    .filter_map(|(p, t)| {
                        p.strip_prefix(head)
                            .and_then(|rest| rest.strip_prefix('/'))
                            .map(|rest| (rest, *t))
                    })
                    .collect();
                let id = crafted_tree(repo, &below);
                lines.push_str(&format!("040000 tree {id}\t{head}\n"));
            }
            Some(_) => {}
        }
    }
    mktree(repo, &lines)
}

/// A bare repository whose `main` is the commit of `tree`.
fn commit_tree_on_main(repo: &Path, tree: &str) {
    let commit = git(repo, &["commit-tree", tree, "-m", "crafted"]);
    git(repo, &["update-ref", "refs/heads/main", &commit]);
}

fn bare_source(s: &Setup, name: &str) -> PathBuf {
    let dir = s.tmp.join(name);
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("dir");
    git(&dir, &["init", "--quiet", "--bare", "-b", "main"]);
    dir
}

#[test]
fn a_hostile_name_refuses_the_whole_overlay() {
    let s = setup(None, OverlayLimits::default());
    let cases: [(&str, &[(&str, &str)]); 7] = [
        (
            "a .git directory in another case, deeper",
            &[("skills/.GIT/config", "x")],
        ),
        (
            "the short name Windows gives .git",
            &[("git~1/config", "x")],
        ),
        (
            "two names that differ only in case",
            &[("CONTEXT.md", "benign"), ("context.md", "evil")],
        ),
        (
            "two directories that differ only in case",
            &[("Kb/a.md", "benign"), ("kb/b.md", "evil")],
        ),
        (
            "a short name Windows could give another file",
            &[("1234567890.md", "benign"), ("123456~1.MD", "evil")],
        ),
        ("a character Windows refuses in a name", &[("a|b.md", "x")]),
        ("a wildcard Windows refuses in a name", &[("what?.md", "x")]),
    ];
    for (what, files) in cases {
        let dir = bare_source(&s, "hostile");
        let mut all = vec![("overlay.cfg", "")];
        all.extend_from_slice(files);
        let tree = crafted_tree(&dir, &all);
        commit_tree_on_main(&dir, &tree);
        let answer = check(&s, &Caller::Owner, "hostile", &source(&dir, ""));
        assert_eq!(answer["error"]["code"], REFUSED, "{what}: {answer}");
        assert!(!s.overlays.join("hostile").exists(), "{what}");
    }
    let _ = fs::remove_dir_all(s.tmp);
}

#[test]
fn a_git_directory_and_every_excluded_name_is_no_part_of_an_overlay() {
    let s = setup(None, OverlayLimits::default());
    let dir = bare_source(&s, "crafted");
    let tree = crafted_tree(
        &dir,
        &[
            ("overlay.cfg", ""),
            (".git/config", "[core]\n\tfsmonitor = \"touch pwned #\"\n"),
            (".git/HEAD", "ref: refs/heads/x\n"),
            ("lib/__pycache__/m.cpython-312.pyc", "x"),
            ("lib/node_modules/p/index.js", "x"),
        ],
    );
    commit_tree_on_main(&dir, &tree);
    let checked = check(&s, &Caller::Owner, "o", &source(&dir, ""));
    let result = &checked["result"];
    let files: Vec<&String> = result["files"].as_object().expect("files").keys().collect();
    assert_eq!(files, ["overlay.cfg"], "{checked}");
    let mut skipped: Vec<&str> = result["skipped"]
        .as_array()
        .expect("skipped")
        .iter()
        .filter_map(Value::as_str)
        .collect();
    skipped.sort_unstable();
    assert_eq!(
        skipped,
        [
            ".git/HEAD",
            ".git/config",
            "lib/__pycache__/m.cpython-312.pyc",
            "lib/node_modules/p/index.js"
        ],
        "{checked}"
    );
    let applied = ask(
        &s.control,
        &Caller::Owner,
        "overlay/apply",
        json!({"token": result["token"], "catalog": "mine"}),
    );
    assert!(applied["result"].is_object(), "{applied}");
    assert!(!s.overlays.join("o/.git").exists());
    assert!(!s.overlays.join("o/lib").exists());
    let _ = fs::remove_dir_all(s.tmp);
}

/// 10^depth leaves as `depth` levels of one repeated subtree, so the repository holds a few objects.
fn bomb_tree(repo: &Path, depth: usize) -> String {
    let mut level = mktree(repo, &format!("100644 blob {}\tf\n", hash_blob(repo, "x")));
    for _ in 0..depth {
        let lines: String = (0..10)
            .map(|i| format!("040000 tree {level}\td{i}\n"))
            .collect();
        level = mktree(repo, &lines);
    }
    level
}

#[test]
fn a_tree_of_a_million_paths_is_refused_as_soon_as_it_passes_the_limit() {
    let s = setup(None, OverlayLimits::default());
    // What a check of a one-file source costs here: git's process starts dominate it, and they cost far more on Windows.
    // The bound is that many round-trips, so it follows the platform and still fails for a refusal that reads a whole tree.
    let small = bare_source(&s, "small");
    let root = mktree(
        &small,
        &format!(
            "100644 blob {}	overlay.cfg
",
            hash_blob(&small, "")
        ),
    );
    commit_tree_on_main(&small, &root);
    let measured = std::time::Instant::now();
    let _ = check(&s, &Caller::Owner, "small", &source(&small, ""));
    // Generous: under a loaded machine the large tree is read far slower than the small one; the refusal still comes long before a whole read.
    let bound = (measured.elapsed() * 80).max(std::time::Duration::from_secs(150));
    // 10^5 paths are read whole and hit the entry limit; 10^6 are cut off by what git may print.
    for (hidden, depth) in [(false, 5), (true, 5), (false, 6)] {
        let dir = bare_source(&s, "bomb");
        let bomb = bomb_tree(&dir, depth);
        // Counted as files, or under an excluded name: either way past the entry limit.
        let name = if hidden { "node_modules" } else { "bomb" };
        let root = mktree(
            &dir,
            &format!(
                "100644 blob {}\toverlay.cfg\n040000 tree {bomb}\t{name}\n",
                hash_blob(&dir, "")
            ),
        );
        commit_tree_on_main(&dir, &root);
        let started = std::time::Instant::now();
        let answer = check(&s, &Caller::Owner, "bomb", &source(&dir, ""));
        assert_eq!(answer["error"]["code"], REFUSED, "{name}: {answer}");
        assert!(
            started.elapsed() < bound,
            "{name}: took {:?}, bound {bound:?}",
            started.elapsed()
        );
        assert!(!s.overlays.join("bomb").exists());
    }
    let _ = fs::remove_dir_all(s.tmp);
}

#[test]
fn a_transport_a_source_may_not_name_is_never_run() {
    let s = setup(None, OverlayLimits::default());
    let marker = s.tmp.join("ran");
    let command = format!(
        "ext::sh -c touch% {}",
        marker.to_string_lossy().replace('\\', "/")
    );
    let answer = check(
        &s,
        &Caller::Owner,
        "ext",
        &json!({"repo": command, "ref": "main", "path": ""}),
    );
    assert!(answer["error"].is_object(), "{answer}");
    assert!(!marker.exists(), "the source's own command ran");
    let _ = fs::remove_dir_all(s.tmp);
}

#[test]
fn a_commit_id_pins_that_commit_whatever_branch_carries_its_name_and_a_short_id_names_none() {
    let s = setup(None, OverlayLimits::default());
    let up = repo(&s.tmp, "up", &[("overlay.cfg", "name = \"pinned\"\n")]);
    let pinned = git(&up, &["rev-parse", "HEAD"]);
    change(&up, &[("overlay.cfg", "name = \"other\"\n")], "second");
    git(&up, &["branch", &pinned, "main"]);
    let at = |reference: &str| {
        ask(
            &s.control,
            &Caller::Owner,
            "overlay/check",
            plus(
                json!({"name": "o"}),
                json!({"repo": source(&up, "")["repo"], "ref": reference, "path": ""}),
            ),
        )
    };
    let answer = at(&pinned);
    assert_eq!(answer["result"]["commit"], pinned, "{answer}");
    assert_eq!(
        answer["result"]["manifest"], "name = \"pinned\"\n",
        "{answer}"
    );
    let short = at(&pinned[..7]);
    assert!(short["error"].is_object(), "{short}");
    let _ = fs::remove_dir_all(s.tmp);
}

#[test]
fn preparing_needs_both_grants_an_installed_overlay_and_removing_it_takes_what_was_prepared_away() {
    let s = setup(None, OverlayLimits::default());
    let folder = s.overlays.join("plain");
    fs::create_dir_all(&folder).expect("folder");
    fs::write(folder.join("overlay.cfg"), "name = \"plain\"\n").expect("manifest");
    let digest =
        coqui_aos::tree_digest(&coqui_aos::StdFs, &folder, &coqui_aos::Settings::default())
            .expect("digest")
            .digest
            .to_string();
    fs::write(
        s.overlays.join("plain.json"),
        json!({"source": "x", "commit": "y", "digest": digest, "files": {}}).to_string(),
    )
    .expect("record");

    // An overlay with nothing to install and no setup has nothing to prepare, and records nothing.
    let nothing = ask(
        &s.control,
        &Caller::Owner,
        "overlay/prepare",
        json!({"name": "plain"}),
    );
    assert_eq!(
        nothing["result"],
        json!({"phase": null, "steps": []}),
        "{nothing}"
    );
    assert!(!s.overlays.join(".prepared").exists());
    let missing = ask(
        &s.control,
        &Caller::Owner,
        "overlay/prepare",
        json!({"name": "nowhere"}),
    );
    assert_eq!(missing["error"]["code"], REFUSED, "{missing}");

    // Writing overlays is not enough to start programs, nor is starting them enough to write overlays.
    let writer = key("sha256:aa", &[Grant::OverlayRead, Grant::OverlayWrite]);
    let starter = key("sha256:bb", &[Grant::OverlayRead, Grant::StorePrograms]);
    for who in [&writer, &starter] {
        let denied = ask(&s.control, who, "overlay/prepare", json!({"name": "plain"}));
        assert_eq!(denied["error"]["code"], DENIED, "{denied}");
    }

    // What was prepared goes with the overlay: its environment, its state directory and its record.
    let environment = s.overlays.join(".environments/plain/python");
    fs::create_dir_all(&environment).expect("environment");
    fs::create_dir_all(s.overlays.join(".state/plain")).expect("state");
    fs::create_dir_all(s.overlays.join(".prepared")).expect("record folder");
    fs::write(
        s.overlays.join(".prepared/plain.json"),
        json!({"digest": digest, "phase": "install"}).to_string(),
    )
    .expect("prepared");
    let removed = ask(
        &s.control,
        &Caller::Owner,
        "overlay/remove",
        json!({"name": "plain"}),
    );
    assert_eq!(removed["result"], json!({"removed": true}), "{removed}");
    for left in [
        ".environments/plain",
        ".state/plain",
        ".prepared/plain.json",
        "plain",
        "plain.json",
    ] {
        assert!(!s.overlays.join(left).exists(), "{left} was left");
    }
    let _ = fs::remove_dir_all(s.tmp);
}

#[test]
fn what_an_installed_overlay_needs_is_checked_on_the_host_by_a_key_that_may_start_programs() {
    let s = setup(None, OverlayLimits::default());
    let folder = s.overlays.join("needy");
    fs::create_dir_all(&folder).expect("folder");
    fs::write(
        folder.join("overlay.cfg"),
        "[runtime]\ncommands = [\"canoa-test-absent-tool\", \"npm\"]\n",
    )
    .expect("manifest");
    let digest =
        coqui_aos::tree_digest(&coqui_aos::StdFs, &folder, &coqui_aos::Settings::default())
            .expect("digest")
            .digest
            .to_string();
    fs::write(
        s.overlays.join("needy.json"),
        json!({"source": "x", "commit": "y", "digest": digest, "files": {}}).to_string(),
    )
    .expect("record");

    let asked = ask(
        &s.control,
        &Caller::Owner,
        "overlay/needs",
        json!({"name": "needy"}),
    );
    let items = asked["result"]["items"].as_array().expect("items");
    let keys: Vec<&str> = items
        .iter()
        .filter_map(|item| item["key"].as_str())
        .collect();
    assert_eq!(
        keys,
        [
            "runtime.commands: canoa-test-absent-tool",
            "runtime.commands: npm"
        ],
        "{asked}"
    );
    assert_eq!(items[0]["state"], "off");
    assert!(items[0].get("offer").is_none(), "{}", items[0]);
    // Whether `npm` is here depends on this computer; when it is not, the Store's Node.js is what is offered.
    if items[1]["state"] == "off" {
        assert_eq!(items[1]["offer"], "node_store", "{}", items[1]);
    }

    // Asking starts programs, so reading overlays is not enough; one that is not installed is refused.
    let reader = key("sha256:cc", &[Grant::OverlayRead]);
    let denied = ask(
        &s.control,
        &reader,
        "overlay/needs",
        json!({"name": "needy"}),
    );
    assert_eq!(denied["error"]["code"], DENIED, "{denied}");
    let both = key("sha256:dd", &[Grant::OverlayRead, Grant::StorePrograms]);
    let allowed = ask(&s.control, &both, "overlay/needs", json!({"name": "needy"}));
    assert_eq!(allowed["result"]["items"], asked["result"]["items"]);
    let missing = ask(
        &s.control,
        &both,
        "overlay/needs",
        json!({"name": "nowhere"}),
    );
    assert_eq!(missing["error"]["code"], REFUSED, "{missing}");
    let _ = fs::remove_dir_all(s.tmp);
}

#[test]
fn read_ahead_refuses_a_parameter_of_the_wrong_type_naming_it() {
    let s = setup(None, OverlayLimits::default());
    let who = Caller::Owner;
    for (params, member) in [
        (json!({"entries": "all"}), "entries"),
        (json!({"os": 3, "entries": []}), "os"),
        (
            json!({"entries": [{"id": "a", "kind": "overlay", "name": 4}]}),
            "name",
        ),
        (
            json!({"entries": [{"id": "a", "kind": "overlay", "name": "n", "repo": false}]}),
            "repo",
        ),
    ] {
        let refused = ask(&s.control, &who, "store/read_ahead", params);
        assert_eq!(refused["error"]["code"], BAD_PARAMS, "{refused}");
        let why = refused["error"]["message"].as_str().expect("a reason");
        assert!(
            why.contains(member) && why.contains("store/read_ahead"),
            "{why}"
        );
    }
    let _ = fs::remove_dir_all(s.tmp);
}

fn local_source(dir: &Path) -> Value {
    json!({"uri": guamo::Uri::from_path(dir).expect("file URI").as_str()})
}

#[test]
fn plan_refusals_distinguish_unknown_dropped_and_expired_plans() {
    let s = setup(None, OverlayLimits::default());
    let who = Caller::Owner;
    let upstream = repo(&s.tmp, "up", &[("OVERLAY.md", "x\n")]);
    let src = local_source(&upstream);

    let unknown = ask(
        &s.control,
        &who,
        "overlay/apply",
        json!({"token": "ov-missing"}),
    );
    assert_eq!(unknown["error"]["code"], REFUSED, "{unknown}");
    let unknown_msg = unknown["error"]["message"].as_str().expect("message");
    assert!(
        unknown_msg.contains("unknown"),
        "expected unknown plan reason, got: {unknown_msg}"
    );

    let first_checked = check(&s, &who, "o-0", &src);
    let first = first_checked["result"]["token"]
        .as_str()
        .unwrap_or_else(|| panic!("expected token: {first_checked}"))
        .to_owned();
    for i in 1..=16 {
        let checked = check(&s, &who, &format!("o-{i}"), &src);
        assert!(checked["result"]["token"].is_string(), "{checked}");
    }
    let dropped = ask(&s.control, &who, "overlay/apply", json!({"token": first}));
    assert_eq!(dropped["error"]["code"], REFUSED, "{dropped}");
    let dropped_msg = dropped["error"]["message"].as_str().expect("message");
    assert!(
        dropped_msg.contains("dropped") && dropped_msg.contains("16"),
        "expected dropped-plan reason naming cap 16, got: {dropped_msg}"
    );

    let other = key("other", &BOTH);
    let other_read = ask(&s.control, &other, "overlay/apply", json!({"token": first}));
    let other_msg = other_read["error"]["message"].as_str().expect("message");
    assert!(
        other_msg.contains("unknown"),
        "other key must see unknown, got: {other_msg}"
    );
    let _ = fs::remove_dir_all(s.tmp);

    let capped = setup(
        None,
        OverlayLimits {
            max_plans: 2,
            ..OverlayLimits::default()
        },
    );
    let up2 = repo(&capped.tmp, "up", &[("OVERLAY.md", "x\n")]);
    let src2 = local_source(&up2);
    let c0 = check(&capped, &who, "c-0", &src2);
    let gone_by_two = c0["result"]["token"]
        .as_str()
        .unwrap_or_else(|| panic!("expected token: {c0}"))
        .to_owned();
    assert!(check(&capped, &who, "c-1", &src2)["result"]["token"].is_string());
    assert!(check(&capped, &who, "c-2", &src2)["result"]["token"].is_string());
    let capped_err = ask(
        &capped.control,
        &who,
        "overlay/apply",
        json!({"token": gone_by_two}),
    );
    let capped_msg = capped_err["error"]["message"].as_str().expect("message");
    assert!(
        capped_msg.contains("dropped") && capped_msg.contains("2"),
        "expected dropped-plan reason naming configured cap 2, got: {capped_msg}"
    );
    let _ = fs::remove_dir_all(capped.tmp);

    let short = setup(
        None,
        OverlayLimits {
            plan_time: std::time::Duration::from_secs(1),
            ..OverlayLimits::default()
        },
    );
    let up3 = repo(&short.tmp, "up", &[("OVERLAY.md", "x\n")]);
    let exp_checked = check(&short, &who, "e-0", &local_source(&up3));
    let exp_token = exp_checked["result"]["token"]
        .as_str()
        .unwrap_or_else(|| panic!("expected token: {exp_checked}"))
        .to_owned();
    std::thread::sleep(std::time::Duration::from_millis(1100));
    let expired = ask(
        &short.control,
        &who,
        "overlay/apply",
        json!({"token": exp_token}),
    );
    assert_eq!(expired["error"]["code"], REFUSED, "{expired}");
    let expired_msg = expired["error"]["message"].as_str().expect("message");
    assert!(
        expired_msg.contains("expired") && expired_msg.contains("1 second"),
        "expected expired-plan reason naming 1 second life, got: {expired_msg}"
    );
    let _ = fs::remove_dir_all(short.tmp);
}

#[test]
fn the_folder_a_local_repository_names_is_read_from_its_address_or_its_path() {
    for (repo, folder) in [
        ("file:///srv/my%20lists", "/srv/my lists"),
        ("file:///C:/my%20lists", "C:/my lists"),
        ("/srv/my%20lists", "/srv/my%20lists"),
        ("C:/my lists", "C:/my lists"),
    ] {
        assert_eq!(
            super::overlays::local_path(repo),
            std::path::PathBuf::from(folder),
            "{repo}"
        );
    }
}

#[test]
fn a_tree_is_read_from_git_in_as_many_runs_for_many_files_as_for_one() {
    let tmp = dir("tree-runs");
    let runs = |name: &str, files: usize| {
        let made: Vec<(String, String)> = (0..files)
            .map(|n| (format!("team/{n}.md"), format!("file {n}\n")))
            .collect();
        let made: Vec<(&str, &str)> = made
            .iter()
            .map(|(path, text)| (path.as_str(), text.as_str()))
            .collect();
        let source = source(&repo(&tmp, name, &made), "team");
        let overlays = std::sync::Arc::new(Overlays::new(
            Some(tmp.join(format!("{name}-kept"))),
            OverlayLimits::default(),
        ));
        let content =
            crate::content::Content::built_in(crate::store::sources::Fetching::default(), None)
                .git_through(&overlays);
        let tree = overlays
            .fetch_tree(
                &content,
                source["repo"].as_str().expect("a url"),
                Some("main"),
                "team",
                Trust::Isolated,
                &OverlayLimits::default(),
            )
            .expect("read");
        assert_eq!(tree.files.len(), files);
        let last = files - 1;
        assert_eq!(
            tree.files[&format!("{last}.md")],
            format!("file {last}\n").into_bytes()
        );
        overlays.git_runs()
    };
    assert_eq!(runs("one", 1), runs("many", 12));
}
