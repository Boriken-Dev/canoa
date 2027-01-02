//! A limit one run's turn ended on, as the next run finds it.

use std::io::Write as _;
use std::process::{Output, Stdio};

use serde_json::Value;
use sha2::Digest as _;

use super::{FULL_ACCESS, Place, claude_login, claude_program, example, quoted, said};

/// Signs `name` in to Claude Code's stand-in; the part of its folder's name that is the account's alone.
fn sign_in(place: &Place, name: &str) -> String {
    let mut child = place
        .command(&[
            "accounts",
            "add",
            name,
            "--provider",
            "claude_accounts",
            "--method",
            "subscription",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("canoa runs");
    child
        .stdin
        .take()
        .expect("its input")
        .write_all(b"123456#stand-in\n")
        .expect("written");
    let added = child.wait_with_output().expect("ended");
    assert_eq!(added.status.code(), Some(0), "{}", said(&added));
    let listed = place.run(&["accounts", "list", "--format", "json"]);
    let id = String::from_utf8_lossy(&listed.stdout)
        .lines()
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .find(|account| account["name"] == name)
        .and_then(|account| account["id"].as_str().map(str::to_owned))
        .unwrap_or_else(|| panic!("no account {name}: {}", said(&listed)));
    // The host names an account's folder by a digest of its id.
    sha2::Sha256::digest(id.as_bytes())
        .iter()
        .take(12)
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// A run on a pool goes to the account that has usage left, and is refused once each has run out: the limit is the account's that
/// served, and each run is a process of its own.
#[test]
fn a_pool_goes_on_with_its_other_account_until_each_ran_out() {
    let place = Place::new("");
    let program = claude_program(&place);
    let entry = format!(
        "[secrets]\naccounts = \"file\"\n\n{FULL_ACCESS}[host.agents.Claude]\nharness = \"claude\"\nexecutable = {}\n\
             profiles = [\"full-access\"]\naccount_settings = {{ usage_endpoint = \"http://127.0.0.1:9\" }}\n",
        quoted(&program.to_string_lossy())
    );
    std::fs::write(place.config(), entry).expect("written");
    let (one, two) = (sign_in(&place, "one"), sign_in(&place, "two"));
    let config = std::fs::read_to_string(place.config()).expect("canoa.cfg");
    let config = config.replace(
        "profiles = [\"full-access\"]\n",
        "profiles = [\"full-access\"]\naccounts = [\"both\"]\n",
    ) + "\n[host.pools.both]\nstandard = \"claude-code\"\naccounts = [\"one\", \"two\"]\n\n\
          [host.roles.r]\nmembers = [{ agent = \"Claude\", account = \"both\" }]\n";
    std::fs::write(place.config(), config).expect("written");
    let brief = place.scratch.0.join("brief.txt");
    std::fs::write(&brief, "limit now").expect("written");
    let work = place.work();
    // A run while the account whose folder holds `spent` is used up.
    let run = |spent: &str| -> Output {
        place
            .command(&[
                "run",
                "--role",
                "r",
                "--cwd",
                work.to_str().expect("text"),
                "--brief",
                brief.to_str().expect("text"),
                "--json",
            ])
            .env("STANDIN_LIMIT_IN", spent)
            .output()
            .expect("runs")
    };
    let first = run(&one);
    assert_eq!(first.status.code(), Some(10), "{}", said(&first));
    // An account with usage left gets as far as the stand-in's question, which nobody answers.
    let other = run(&one);
    assert_eq!(other.status.code(), Some(5), "{}", said(&other));
    let row: Value = serde_json::from_slice(&other.stdout).expect("the row");
    let stopped = place.run(&["task", row["id"].as_str().expect("its id"), "--stop"]);
    assert_eq!(stopped.status.code(), Some(0), "{}", said(&stopped));
    let second = run(&two);
    assert_eq!(second.status.code(), Some(10), "{}", said(&second));
    let none = run(&two);
    assert_eq!(none.status.code(), Some(4), "{}", said(&none));
}

#[test]
fn roles_shows_its_members_and_gives_up_on_a_login_that_does_not_answer() {
    let place = Place::new("");
    let program = claude_program(&place);
    let login = claude_login(&place.scratch.0.join("logins"), ".claude-ana", "pro");
    // Takes connections into its backlog and never answers them.
    let silent = std::net::TcpListener::bind("127.0.0.1:0").expect("a port");
    let address = silent.local_addr().expect("its address");
    std::fs::write(
        place.config(),
        format!(
            "[host.agents.Claude]\nharness = \"claude\"\nexecutable = {}\nlogin_dir = {}\n\
             account_settings = {{ usage_endpoint = \"http://{address}\" }}\n\n\
             [host.roles.r]\nmembers = [{{ agent = \"Claude\" }}]\n",
            quoted(&program.to_string_lossy()),
            quoted(&login.to_string_lossy())
        ),
    )
    .expect("written");
    let began = std::time::Instant::now();
    let shown = place.run(&["roles"]);
    let took = began.elapsed();
    assert_eq!(shown.status.code(), Some(0), "{}", said(&shown));
    let text = String::from_utf8_lossy(&shown.stdout);
    let (outline, standing) = text.split_once("\n\n").expect("two parts");
    assert!(
        outline.contains("reading each login's usage") && outline.contains("Claude"),
        "{text}"
    );
    assert!(
        standing.contains("not read in time") && standing.contains("that was read"),
        "{text}"
    );
    assert!(took < std::time::Duration::from_secs(45), "{took:?}");
}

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

/// A scripted agent `ana` and a role `r` of it whose one member is `member` (`agent = "ana"` and what more it names).
fn ana_and_a_role(member: &str) -> String {
    format!(
        "[host.agents.ana]\nprogram = {}\nargs = [\"--scripted\", \"--modes=default,bypassPermissions\"]\nlisten = \"127.0.0.1:0\"\n\n\
         [host.roles.r]\nmembers = [{{ agent = \"ana\"{member} }}]\n",
        quoted(&example("stdio_agent", false).to_string_lossy())
    )
}

/// `canoa run --agent ana --model fast` of `brief`, with no role; what it printed.
fn run_on_ana(place: &Place, brief: &str) -> Output {
    let file = place
        .scratch
        .0
        .join(format!("brief-{}.txt", super::nanos()));
    std::fs::write(&file, brief).expect("written");
    let work = place.work();
    place.run(&[
        "run",
        "--agent",
        "ana",
        "--model",
        "fast",
        "--cwd",
        work.to_str().expect("text"),
        "--brief",
        file.to_str().expect("text"),
    ])
}

/// What the service said when the balance of the account was used up.
const NO_CREDIT: &str =
    "Credit balance is too low · Add funds: https://console.example.com/settings/billing?org=7";

/// A run given to an agent by its name, with a model of its own, is refused for credit: the refusal is kept for the agent's
/// login whatever model a role's member names, and `roles` says it was for credit in the service's words.
#[test]
fn a_refusal_for_credit_in_a_run_of_an_agent_by_its_name_is_kept_for_its_login() {
    // Once as a request that failed, once as a failed turn that names no cause.
    for refusal in [
        format!("fail {NO_CREDIT}"),
        format!(r#"fail-turn {{"message":"{NO_CREDIT}"}}"#),
    ] {
        kept_for_its_login(&refusal);
    }
}

fn kept_for_its_login(refusal: &str) {
    let place = Place::new(&ana_and_a_role(""));
    let began = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("after 1970")
        .as_secs();
    let refused = run_on_ana(&place, refusal);
    assert_ne!(refused.status.code(), Some(0), "{}", said(&refused));
    let member = place.role()["members"][0].clone();
    let at = member["refused_at"]
        .as_u64()
        .unwrap_or_else(|| panic!("the refusal was not kept: {member}"));
    assert!(at + 5 >= began, "an older refusal is shown: {member}");
    assert_eq!(member["refused_kind"], "credit", "{member}");
    assert!(!member["serving"].as_bool().unwrap_or(true), "{member}");
    let shown = place.run(&["roles", "r"]);
    let text = String::from_utf8_lossy(&shown.stdout);
    assert!(text.contains("no credit left"), "{text}");
    assert!(text.contains("Credit balance is too low"), "{text}");
    assert!(!text.contains("org=7"), "{text}");
}

/// A turn that ends well on an agent given a run by its name is a word of room for its login, as one of a role's is.
#[test]
fn a_run_of_an_agent_by_its_name_that_ends_well_lifts_what_refused_its_login() {
    for refusal in [
        format!("fail {NO_CREDIT}"),
        "fail usage limit reached".to_owned(),
    ] {
        let place = Place::new(&ana_and_a_role(", model = \"fast\""));
        let refused = run_on_ana(&place, &refusal);
        assert_ne!(refused.status.code(), Some(0), "{}", said(&refused));
        let member = place.role()["members"][0].clone();
        assert!(member["refused_at"].is_u64(), "{refusal}: {member}");
        let well = run_on_ana(&place, "Say hello");
        assert_eq!(well.status.code(), Some(0), "{refusal}: {}", said(&well));
        let member = place.role()["members"][0].clone();
        assert!(member["refused_at"].is_null(), "{refusal}: {member}");
        assert!(member["why_not"].is_null(), "{refusal}: {member}");
    }
}

/// A role that keeps a run where it started still has the limit kept for the runs after it.
#[test]
fn a_limit_of_a_run_that_is_not_moved_is_kept_too() {
    let place = Place::new(&format!("{}retry_task = false\n", spent_then_fresh()));
    let first = place.start("Say hello").wait_with_output().expect("ended");
    assert_eq!(first.status.code(), Some(10), "{}", said(&first));
    let next = place.start("Say hello").wait_with_output().expect("ended");
    assert_eq!(
        String::from_utf8_lossy(&next.stdout).trim(),
        "hello",
        "{}",
        said(&next)
    );
}
