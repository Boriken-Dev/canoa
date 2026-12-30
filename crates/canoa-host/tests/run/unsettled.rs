//! A detached run reports the Git work in progress where it starts.

use super::{Place, said, scripted};

/// `canoa run --detach` in `folder`, with `more` arguments.
fn detached_in(place: &Place, folder: &std::path::Path) -> std::process::Output {
    let brief = place.scratch.0.join("brief.txt");
    std::fs::write(&brief, "Say hi").expect("written");
    place.run(&[
        "run",
        "--role",
        "r",
        "--cwd",
        folder.to_str().expect("text"),
        "--brief",
        brief.to_str().expect("text"),
        "--detach",
    ])
}

#[test]
fn a_detached_run_starts_and_says_what_git_work_is_in_progress() {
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
        let started = detached_in(&place, folder);
        assert_eq!(started.status.code(), Some(0), "{}", said(&started));
        let stderr = String::from_utf8_lossy(&started.stderr);
        assert_eq!(
            stderr.matches(&format!("in the middle of {what}")).count(),
            1,
            "{stderr}"
        );
    }
}
