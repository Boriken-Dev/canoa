//! A detached run is not started in a folder whose git work is half done, unless told to.

use super::{Place, said, scripted};

/// `canoa run --detach` in `folder`, with `more` arguments.
fn detached_in(place: &Place, folder: &std::path::Path, more: &[&str]) -> std::process::Output {
    let brief = place.scratch.0.join("brief.txt");
    std::fs::write(&brief, "Say hi").expect("written");
    let mut args = vec![
        "run",
        "--role",
        "r",
        "--cwd",
        folder.to_str().expect("text"),
        "--brief",
        brief.to_str().expect("text"),
        "--detach",
    ];
    args.extend_from_slice(more);
    place.run(&args)
}

#[test]
fn a_detached_run_is_refused_in_a_folder_in_the_middle_of_a_rebase_unless_told_to_start() {
    let place = Place::new(&scripted());
    // A checkout, and a linked worktree whose `.git` is a file that names its own folder of state.
    let checkout = place.work().join("checkout");
    let inside = checkout.join("src");
    std::fs::create_dir_all(checkout.join(".git").join("rebase-merge")).expect("made");
    std::fs::create_dir_all(&inside).expect("made");
    let linked = place.work().join("linked");
    let state = checkout.join(".git").join("worktrees").join("linked");
    std::fs::create_dir_all(&linked).expect("made");
    std::fs::create_dir_all(&state).expect("made");
    std::fs::write(state.join("MERGE_HEAD"), "0\n").expect("written");
    std::fs::write(
        linked.join(".git"),
        "gitdir: ../checkout/.git/worktrees/linked\n",
    )
    .expect("written");
    for (folder, what) in [(&inside, "a rebase"), (&linked, "a merge")] {
        let refused = detached_in(&place, folder, &[]);
        assert_eq!(refused.status.code(), Some(2), "{}", said(&refused));
        let why = String::from_utf8_lossy(&refused.stderr);
        assert!(
            why.contains(&format!("in the middle of {what}")) && why.contains("--start-anyway"),
            "{why}"
        );
    }
    assert!(place.tasks().is_empty());
    let started = detached_in(&place, &inside, &["--start-anyway"]);
    assert_eq!(started.status.code(), Some(0), "{}", said(&started));
}
