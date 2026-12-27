//! The variables the loaded extensions contribute to a process an environment starts, with the precedence a program the host starts
//! on this computer has: what an extension gives, then the person's `[host.env]` over it, and the caller's own variables over both
//! (the callers keep a name they set).
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "variables are std's"
)]

use indexmap::IndexMap;

use crate::config::HostEnv;
use crate::contributions::{Collected, host_env_ops};
use canoa::contribution::{Applied, EnvAction, EnvOp, Surface, apply_env};

/// What a place is, as far as variables go.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Place<'a> {
    /// The environment's name (`here` for this computer).
    pub(crate) name: &'a str,
    /// Whether it is this computer, whose own variables a path list builds on.
    pub(crate) local: bool,
    /// Whether its paths are written the Windows way (`;`, names without regard to case).
    pub(crate) windows: bool,
}

/// Which start the variables are for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Start {
    /// A process a script starts through the host's reach: scopes `all` and `reach`.
    Reach,
    /// A program the host starts for itself in the environment (an agent or a tool of an entry): scope `all`.
    Program,
}

/// The variables a start in `place` is given: each name once, with its value or `None` to take it out, in the order the operations
/// ended on it. A list that a contribution would put paths in is left alone in a place that is not this computer: its own value is
/// not known here.
pub(crate) fn variables(
    collected: &Collected,
    host_env: &IndexMap<String, HostEnv>,
    place: Place<'_>,
    start: Start,
) -> Vec<(String, Option<String>)> {
    let mut groups = collected.env_groups();
    let own = host_env_ops(host_env);
    if !own.is_empty() {
        groups.push(("host.env".to_owned(), own));
    }
    from_groups(groups, place, start)
}

/// [`variables`] over the operations of `groups` (an extension's id and its operations, lowest first).
pub(crate) fn from_groups(
    mut groups: Vec<(String, Vec<EnvOp>)>,
    place: Place<'_>,
    start: Start,
) -> Vec<(String, Option<String>)> {
    if !place.local {
        for (_, ops) in &mut groups {
            ops.retain(|op| !matches!(op.action, EnvAction::Prepend | EnvAction::Append));
        }
    }
    if groups.iter().all(|(_, ops)| ops.is_empty()) {
        return Vec::new();
    }
    let surface = match start {
        Start::Reach => Surface::Reach { place: place.name },
        Start::Program => Surface::Environment { place: place.name },
    };
    let applied = apply_env(&groups, surface, place.windows, &|name| {
        if place.local {
            std::env::var(name).ok()
        } else {
            None
        }
    });
    let same = |a: &str, b: &str| {
        if place.windows {
            a.eq_ignore_ascii_case(b)
        } else {
            a == b
        }
    };
    // What each extension left is the whole variable as the ones before it left it, so the last word on a name is the value.
    let mut last: Vec<(String, Option<String>)> = Vec::new();
    for Applied { name, value, .. } in applied {
        match last.iter_mut().find(|(held, _)| same(held, &name)) {
            Some(held) => *held = (name, value),
            None => last.push((name, value)),
        }
    }
    // A secret in a value is read now, from the host's store; a variable whose secret is not there is left out.
    last.into_iter()
        .filter_map(|(name, value)| match value {
            None => Some((name, None)),
            Some(text) => crate::contributions::start_value("the host", &name, &text)
                .map(|text| (name, Some(text))),
        })
        .collect()
}

/// [`variables`] from what this process holds, and on this computer the mark of an agent's: these starts are for an agent or
/// for the host. Another computer is told nothing of the mark, since which variables may change there is its owner's to say.
pub(crate) fn current_variables(place: Place<'_>, start: Start) -> Vec<(String, Option<String>)> {
    let mut set = variables(
        &crate::contributions::current(),
        &crate::contributions::host_env(),
        place,
        start,
    );
    if place.local {
        set.retain(|(name, _)| !name.eq_ignore_ascii_case(crate::agent_mark::NAME));
        set.push((
            crate::agent_mark::NAME.to_owned(),
            Some(crate::agent_mark::VALUE.to_owned()),
        ));
    }
    set
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::HostEnv;
    use indexmap::IndexMap;

    fn alpha() -> Collected {
        crate::contributions::tests::collected(&IndexMap::new(), &IndexMap::new())
    }

    fn place(name: &str, local: bool) -> Place<'_> {
        Place {
            name,
            local,
            windows: false,
        }
    }

    fn op(name: &str, action: EnvAction, value: &str, places: &[&str], scope: &[&str]) -> EnvOp {
        let mut op = EnvOp::new(name, action, Some(value.to_owned()));
        op.places = places.iter().map(|each| (*each).to_owned()).collect();
        op.scope = scope.iter().map(|each| (*each).to_owned()).collect();
        op
    }

    #[test]
    fn a_place_a_variable_names_gets_it_a_scope_that_is_not_all_does_not_and_paths_are_left_off_a_remote_place()
     {
        let groups = vec![
            (
                "one".to_owned(),
                vec![
                    op("PLAIN", EnvAction::Set, "1", &["box"], &[]),
                    op("EVERY", EnvAction::Set, "2", &["*"], &["all"]),
                    op("SCRIPTS", EnvAction::Set, "3", &["box"], &["reach"]),
                    op("AGENTS", EnvAction::Set, "4", &["box"], &["agents"]),
                    op("LIST", EnvAction::Prepend, "/x", &["box"], &[]),
                ],
            ),
            (
                "two".to_owned(),
                vec![op("PLAIN", EnvAction::Set, "9", &["box"], &[])],
            ),
        ];
        let program = from_groups(groups.clone(), place("box", false), Start::Program);
        assert_eq!(
            value(&program, "PLAIN"),
            Some(&Some("9".to_owned())),
            "the later extension"
        );
        assert!(value(&program, "EVERY").is_some());
        assert!(
            value(&program, "SCRIPTS").is_none(),
            "reach is for a script's own starts"
        );
        assert!(value(&program, "AGENTS").is_none());
        assert!(
            value(&program, "LIST").is_none(),
            "no path list for a place whose own value is unknown"
        );
        let script = from_groups(groups.clone(), place("box", false), Start::Reach);
        assert!(value(&script, "SCRIPTS").is_some());
        let other = from_groups(groups, place("else", false), Start::Program);
        assert!(value(&other, "PLAIN").is_none() && value(&other, "EVERY").is_some());
    }

    fn value<'a>(set: &'a [(String, Option<String>)], name: &str) -> Option<&'a Option<String>> {
        set.iter().find(|(held, _)| held == name).map(|(_, v)| v)
    }

    #[test]
    fn a_start_on_this_computer_says_it_is_an_agents_and_one_on_another_says_nothing_of_it() {
        let here = current_variables(place("box", true), Start::Program);
        assert_eq!(
            value(&here, crate::agent_mark::NAME),
            Some(&Some(crate::agent_mark::VALUE.to_owned()))
        );
        for start in [Start::Program, Start::Reach] {
            let there = current_variables(place("box", false), start);
            assert_eq!(value(&there, crate::agent_mark::NAME), None, "{there:?}");
        }
    }

    #[test]
    fn an_all_variable_reaches_a_program_in_a_place_its_places_name_and_not_one_they_do_not() {
        let got = alpha();
        let here = variables(&got, &IndexMap::new(), place("here", true), Start::Program);
        assert!(value(&here, "ALPHA_VAR").is_some(), "{here:?}");
        let elsewhere = variables(&got, &IndexMap::new(), place("box", false), Start::Program);
        assert!(
            value(&elsewhere, "ALPHA_VAR").is_none(),
            "a variable whose places are `here` stays off another environment: {elsewhere:?}"
        );
    }

    #[test]
    fn the_persons_host_env_stands_above_what_an_extension_gives_in_a_place() {
        let got = alpha();
        let mut table = IndexMap::new();
        let mine = HostEnv {
            value: Some("mine".to_owned()),
            ..Default::default()
        };
        table.insert("ALPHA_VAR".to_owned(), mine);
        let set = variables(&got, &table, place("here", true), Start::Program);
        assert_eq!(
            value(&set, "ALPHA_VAR"),
            Some(&Some("mine".to_owned())),
            "{set:?}"
        );
    }
}
