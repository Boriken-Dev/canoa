//! The person's own rules for their agent (what its settings refuse or ask about: files and commands), applied to the calls the agent
//! makes to the tools of an environment.
//!
//! An agent applies a rule to the tool the rule names, so a rule on its file or shell tool never matches the MCP tools through
//! which a session reaches an environment, and where those run unasked (an allow rule for the server, a mode that asks about
//! nothing) the person's refusal would not reach the environment. The agent's hook sees the calls of every tool, so the host
//! judges the environment's calls by the same rules, before the agent's own mode and rules, and answers a refusal or a question
//! in the agent's terms. A rule the host cannot place is read as strictly as it can be: a path that cannot be judged against a
//! deny rule is refused.

use canoa::store::protect::Protected;
use canoa::vendor::{PersonRule, RuleAccess, RuleDecision};
use coqui_acp_env::policy::Action;

use super::places::{self, Rules};

/// What the person's rules make of a call.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Judged {
    /// A deny rule names it, or a deny rule cannot be judged against it.
    Deny(String),
    /// An ask rule names it.
    Ask(String),
}

/// What a call reads, writes or runs: each as a kind of access and the path or the command.
fn targets(action: &Action<'_>) -> Vec<(RuleAccess, String)> {
    match action {
        Action::Read(path) | Action::List(path) => vec![(RuleAccess::Read, (*path).to_owned())],
        Action::Write(path) => vec![(RuleAccess::Write, (*path).to_owned())],
        Action::Run {
            program,
            args,
            script,
            ..
        } => {
            let mut line = (*program).to_owned();
            for arg in *args {
                line.push(' ');
                line.push_str(arg);
            }
            let mut all = vec![(RuleAccess::Run, line)];
            if let Some(script) = script {
                all.push((RuleAccess::Run, (*script).to_owned()));
            }
            all
        }
        Action::Shell { command } => vec![(RuleAccess::Run, (*command).to_owned())],
        _ => Vec::new(),
    }
}

/// `command` and each command a shell line makes of it (`;`, `&&`, `||`, `|`, `&` and a new line end one), trimmed.
fn candidates(command: &str) -> Vec<String> {
    let mut all = vec![command.trim().to_owned()];
    let mut current = String::new();
    let mut chars = command.chars().peekable();
    while let Some(c) = chars.next() {
        if matches!(c, ';' | '|' | '&' | '\n' | '\r') {
            if matches!(c, '|' | '&') && chars.peek() == Some(&c) {
                chars.next();
            }
            all.push(current.trim().to_owned());
            current.clear();
        } else {
            current.push(c);
        }
    }
    all.push(current.trim().to_owned());
    all.retain(|each| !each.is_empty());
    all
}

/// Whether `text` is the whole of what `pattern` says, `*` standing for any text.
fn glob(pattern: &[char], text: &[char]) -> bool {
    match pattern.split_first() {
        None => text.is_empty(),
        Some(('*', rest)) => (0..=text.len()).any(|skip| glob(rest, &text[skip..])),
        Some((c, rest)) => text.first() == Some(c) && glob(rest, &text[1..]),
    }
}

/// Whether one of `rules` (the commands they name) names `command` or one of the commands it holds.
fn names_command(rules: &[&PersonRule], command: &str) -> bool {
    let candidates = candidates(command);
    rules.iter().any(|rule| match &rule.pattern {
        None => true,
        Some(pattern) => {
            let pattern: Vec<char> = pattern.chars().collect();
            candidates
                .iter()
                .any(|each| glob(&pattern, &each.chars().collect::<Vec<_>>()))
        }
    })
}

/// Whether `rules` (the paths they name) name `path` as an environment with `paths` places it; why it cannot be said, when it
/// cannot.
fn names_path(rules: &[&PersonRule], paths: &Rules, path: &str) -> Result<bool, String> {
    if rules.is_empty() {
        return Ok(false);
    }
    if rules.iter().any(|rule| rule.pattern.is_none()) {
        return Ok(true);
    }
    let list = Protected::new(rules.iter().filter_map(|rule| rule.pattern.as_deref()));
    places::protected(&list, paths, path)
}

/// What the person's rules make of `action`, an environment's call, whose paths `paths` judge; `None` when no rule names it. The
/// rules are read by `load` only when the call acts on something.
pub(crate) fn judge(
    load: &dyn Fn() -> Vec<PersonRule>,
    paths: &Rules,
    action: &Action<'_>,
) -> Option<Judged> {
    let targets = targets(action);
    if targets.is_empty() {
        return None;
    }
    let rules = load();
    for decision in [RuleDecision::Deny, RuleDecision::Ask] {
        for (access, target) in &targets {
            let of_kind: Vec<&PersonRule> = rules
                .iter()
                .filter(|rule| rule.decision == decision && rule.access == *access)
                .collect();
            let named = match access {
                RuleAccess::Run => Ok(names_command(&of_kind, target)),
                _ => names_path(&of_kind, paths, target),
            };
            let what = match access {
                RuleAccess::Read => "reads",
                RuleAccess::Write => "changes",
                RuleAccess::Run => "runs",
                _ => "does",
            };
            match (decision, named) {
                (RuleDecision::Deny, Ok(true)) => {
                    return Some(Judged::Deny(format!(
                        "The person's own rules for this agent refuse a call that {what} {target}: it is refused in the environment too."
                    )));
                }
                (RuleDecision::Deny, Err(why)) => {
                    return Some(Judged::Deny(format!(
                        "The person's own rules for this agent refuse some places, and {why}"
                    )));
                }
                (_, Ok(true) | Err(_)) => {
                    return Some(Judged::Ask(format!(
                        "The person's own rules for this agent ask about a call that {what} {target}."
                    )));
                }
                (_, Ok(false)) => {}
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rule(decision: RuleDecision, access: RuleAccess, pattern: Option<&str>) -> PersonRule {
        PersonRule::new(decision, access, pattern.map(str::to_owned))
    }

    fn judged(rules: &[PersonRule], action: &Action<'_>) -> Option<Judged> {
        judge(&|| rules.to_vec(), &Rules::default(), action)
    }

    fn run<'a>(program: &'a str, args: &'a [String], script: Option<&'a str>) -> Action<'a> {
        Action::Run {
            program,
            args,
            cwd: None,
            script,
        }
    }

    #[test]
    fn a_deny_rule_for_reading_a_path_refuses_the_environments_read_of_it_and_a_write_is_not_a_read()
     {
        let rules = [rule(RuleDecision::Deny, RuleAccess::Read, Some(".env"))];
        assert!(matches!(
            judged(&rules, &Action::Read("/work/app/.env")),
            Some(Judged::Deny(_))
        ));
        assert!(matches!(
            judged(&rules, &Action::List("/work/app/.env")),
            Some(Judged::Deny(_))
        ));
        assert_eq!(judged(&rules, &Action::Write("/work/app/.env")), None);
        assert_eq!(judged(&rules, &Action::Read("/work/app/main.rs")), None);
    }

    #[test]
    fn a_capability_and_a_terminal_have_nothing_to_read_write_or_run() {
        let rules = [rule(RuleDecision::Deny, RuleAccess::Read, None)];
        assert_eq!(judged(&rules, &Action::Capability("snapshot")), None);
        assert_eq!(judged(&rules, &Action::Terminal { cwd: None }), None);
        assert!(judged(&rules, &Action::Read("/x")).is_some());
    }

    #[test]
    fn a_deny_beats_an_ask_and_an_ask_alone_asks() {
        let both = [
            rule(RuleDecision::Ask, RuleAccess::Write, Some("src")),
            rule(RuleDecision::Deny, RuleAccess::Write, Some("src/secret.rs")),
        ];
        assert!(matches!(
            judged(&both, &Action::Write("/w/src/secret.rs")),
            Some(Judged::Deny(_))
        ));
        assert!(matches!(
            judged(&both, &Action::Write("/w/src/lib.rs")),
            Some(Judged::Ask(_))
        ));
    }

    #[test]
    fn a_command_rule_names_the_program_a_shell_script_and_each_command_of_a_line() {
        let rules = [
            rule(RuleDecision::Deny, RuleAccess::Run, Some("rm")),
            rule(RuleDecision::Deny, RuleAccess::Run, Some("rm *")),
            rule(RuleDecision::Ask, RuleAccess::Run, Some("git push *")),
        ];
        let denied = |program: &str, args: &[&str], script: Option<&str>| {
            let args: Vec<String> = args.iter().map(|arg| (*arg).to_owned()).collect();
            matches!(
                judged(&rules, &run(program, &args, script)),
                Some(Judged::Deny(_))
            )
        };
        assert!(denied("rm", &["-rf", "x"], None));
        assert!(denied(
            "bash",
            &["-c", "ls && rm -rf x"],
            Some("ls && rm -rf x")
        ));
        assert!(denied(
            "/bin/sh",
            &["-c", "echo a; rm b"],
            Some("echo a; rm b")
        ));
        assert!(!denied("rmdir", &["x"], None));
        assert!(!denied("ls", &["rm"], None));
        let args = vec!["push".to_owned(), "origin".to_owned()];
        assert!(matches!(
            judged(&rules, &run("git", &args, None)),
            Some(Judged::Ask(_))
        ));
        assert!(matches!(
            judged(&rules, &Action::Shell { command: "rm x\n" }),
            Some(Judged::Deny(_))
        ));
    }

    #[test]
    fn a_path_a_deny_rule_cannot_place_is_refused_and_an_ask_rule_asks() {
        let anchored = |decision| [rule(decision, RuleAccess::Read, Some("/etc"))];
        assert!(matches!(
            judged(&anchored(RuleDecision::Deny), &Action::Read("etc/passwd")),
            Some(Judged::Deny(why)) if why.contains("give the full path")
        ));
        assert!(matches!(
            judged(&anchored(RuleDecision::Ask), &Action::Read("etc/passwd")),
            Some(Judged::Ask(_))
        ));
        assert!(matches!(
            judged(&anchored(RuleDecision::Deny), &Action::Read("/etc/passwd")),
            Some(Judged::Deny(_))
        ));
    }

    #[test]
    fn the_rules_are_read_only_for_a_call_that_acts_on_something() {
        let loaded = std::cell::Cell::new(0);
        let load = || {
            loaded.set(loaded.get() + 1);
            Vec::new()
        };
        assert_eq!(
            judge(&load, &Rules::default(), &Action::Capability("x")),
            None
        );
        assert_eq!(loaded.get(), 0);
        assert_eq!(judge(&load, &Rules::default(), &Action::Read("/x")), None);
        assert_eq!(loaded.get(), 1);
    }
}
