//! A limit one run's turn ended on, as the next run finds it.

use super::{Place, example, quoted, said};

/// A role of two members, the first of which ends every turn on a usage limit.
fn spent_then_fresh() -> String {
    let agent = quoted(&example("stdio_agent", false).to_string_lossy());
    format!(
        "[host.agents.spent]\nprogram = {agent}\nargs = [\"--scripted\", \"--modes=default,bypassPermissions\", \"--limit=usage limit reached, try again in 5 hours\"]\n\
         listen = \"127.0.0.1:0\"\n\n\
         [host.agents.fresh]\nprogram = {agent}\nargs = [\"--scripted\", \"--modes=default,bypassPermissions\"]\nlisten = \"127.0.0.1:0\"\n\n\
         [host.roles.r]\nmembers = [{{ agent = \"spent\" }}, {{ agent = \"fresh\" }}]\n"
    )
}

/// Each run is a process of its own: the second is not given the login the first's turn ran out on.
#[test]
fn a_login_that_ran_out_in_one_run_is_not_picked_by_the_next() {
    let place = Place::new(&spent_then_fresh());
    let first = place.start("Say hello").wait_with_output().expect("ended");
    assert_eq!(first.status.code(), Some(0), "{}", said(&first));
    let note = "Another agent began it";
    assert!(
        String::from_utf8_lossy(&first.stdout).contains(note),
        "{}",
        said(&first)
    );
    let next = place.start("Say hello").wait_with_output().expect("ended");
    assert_eq!(next.status.code(), Some(0), "{}", said(&next));
    assert_eq!(
        String::from_utf8_lossy(&next.stdout).trim(),
        "hello",
        "the second run went to the member that had run out: {}",
        said(&next)
    );
}
