//! The key a person most likely meant, told from a type's schema.
//!
//! A key a table does not declare is never told by its own text: it is the person's and may be a pasted secret. What can be told
//! is a key the type does declare, and the closest one is a better hint than none. This is the one place that looks for it, over
//! the schema of the type that refused the key, for every table of canoa.cfg and the portal's.

use coqui_acp_api::guatiao::schema::{KindRef, SchemaRef, inline_refs};
use coqui_acp_api::guatiao::{MapError, Schema, Tag, Value};

/// A key's path with each open map's key written as a step of the path: `host.agents[a].x` as `host.agents.a.x`. A position
/// in a list stays `[2]`.
pub(crate) fn dotted(path: &str) -> String {
    let mut out = String::with_capacity(path.len());
    let mut rest = path;
    while let Some((before, after)) = rest.split_once('[') {
        out.push_str(before);
        match after.split_once(']') {
            Some((inside, tail)) if !inside.bytes().all(|byte| byte.is_ascii_digit()) => {
                out.push('.');
                out.push_str(inside);
                // A field read inside the entry follows its bracket with no separator.
                if !tail.is_empty() && !tail.starts_with(['.', '[']) {
                    out.push('.');
                }
                rest = tail;
            }
            // A position in a list: a field read inside the entry follows it with a separator too, `members[0].agent`.
            Some((inside, tail)) => {
                out.push('[');
                out.push_str(inside);
                out.push(']');
                if !tail.is_empty() && !tail.starts_with(['.', '[']) {
                    out.push('.');
                }
                rest = tail;
            }
            None => {
                out.push('[');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

/// What a type's reading refused: the key's dotted path (empty for the document itself) and what it needed there, never a value.
/// A key nobody declared is told by `unknown`, which is given the table's path and the key, and the path is then the table's.
pub(crate) fn refused(
    error: &MapError,
    unknown: &dyn Fn(&str, &str) -> String,
) -> (String, String) {
    match error {
        MapError::BadValue { key, expected }
            if expected == "a key the type declares" || expected == "a declared field" =>
        {
            let key = dotted(key);
            match key.rsplit_once('.') {
                Some((parent, last)) => (parent.to_owned(), unknown(parent, last)),
                None => (String::new(), unknown("", &key)),
            }
        }
        MapError::BadValue { key, expected } if expected == "a key given once" => {
            (dotted(key), "a key is given twice".to_owned())
        }
        MapError::BadValue { key, expected } => (dotted(key), format!("not {expected}")),
        MapError::MissingKey { key } => (dotted(key), "a value is required".to_owned()),
        MapError::WrongType {
            key,
            expected,
            found,
        } => (
            dotted(key),
            format!(
                "expected {}, found {}",
                kind_of(Some(*expected)),
                kind_of(*found)
            ),
        ),
        _ => (String::new(), "not of the expected shape".to_owned()),
    }
}

/// A kind in a sentence.
fn kind_of(tag: Option<Tag>) -> &'static str {
    match tag {
        Some(Tag::GUATIAO_BOOL) => "true or false",
        Some(Tag::GUATIAO_NUMBER) => "a number",
        Some(Tag::GUATIAO_STRING) => "text",
        Some(Tag::GUATIAO_LIST) => "a list",
        Some(Tag::GUATIAO_MAP) => "a table",
        Some(Tag::GUATIAO_NULL) => "nothing",
        _ => "another kind of value",
    }
}

/// What the `parent` table of a `T` declares that is nearest to `unknown`, or nothing when nothing is near.
///
/// `parent` is the dotted path of the table that refused the key (`host.agents.a`), empty for `T`'s own top level; a step that is
/// not a field of the table is a key of an open map and goes to its values. The key itself is only compared, never returned.
pub(crate) fn nearest<T: Schema>(parent: &str, unknown: &str) -> Option<String> {
    let schema = inline_refs(&T::schema().ok()?).ok()?;
    let declared = declared_in(&schema, parent)?;
    nearest_of(unknown, declared.iter().map(String::as_str)).map(str::to_owned)
}

/// The sentence that tells a key nobody declared: that the table does not know it, and the declared key nearest to it when one is.
pub(crate) fn unknown_with<T: Schema>(what: &str, parent: &str, unknown: &str) -> String {
    match nearest::<T>(parent, unknown) {
        Some(near) => format!("{what}; did you mean `{near}`?"),
        None => what.to_owned(),
    }
}

/// The keys the table at `parent` declares. A step of the path may end in the positions of a list (`members[0]`): the table is
/// then what the list holds.
fn declared_in(schema: &Value, parent: &str) -> Option<Vec<String>> {
    let mut kind = KindRef::Map(schema);
    if !parent.is_empty() {
        for step in parent.split('.') {
            let (name, positions) = match step.split_once('[') {
                Some((name, rest)) => (name, rest.matches(']').count()),
                None => (step, 0),
            };
            if !name.is_empty() {
                kind = match kind {
                    KindRef::Map(table) => match SchemaRef::new(table)?.find(name) {
                        Some(field) => field.kind(),
                        None => kind.values(),
                    },
                    KindRef::MapOf(_) => kind.values(),
                    _ => return None,
                };
            }
            for _ in 0..positions {
                kind = kind.items();
            }
        }
    }
    let names: Vec<String> = match kind {
        KindRef::Map(_) => kind.fields().map(|field| field.key().to_owned()).collect(),
        _ => return None,
    };
    (!names.is_empty()).then_some(names)
}

/// The declared name nearest to `unknown`, when one is near enough to be a slip of the keys: a slip is a letter missing, added,
/// changed or two swapped, or the same word in another case or with `-` for `_`; the nearer a long word is, the likelier it is.
/// Used for the names of a table's entries as well (`[host.roles.R] members`' `agent`, which names an entry).
pub(crate) fn nearest_of<'a>(
    unknown: &str,
    declared: impl Iterator<Item = &'a str>,
) -> Option<&'a str> {
    let unknown = unknown.to_ascii_lowercase().replace('-', "_");
    // A key of a length no setting has is no slip of one (a pasted secret is long).
    if unknown.is_empty() || unknown.chars().count() > 48 {
        return None;
    }
    let mut best: Option<(usize, &str)> = None;
    for name in declared {
        let distance = distance(&unknown, &name.to_ascii_lowercase().replace('-', "_"));
        let allowed = (name.chars().count().max(unknown.chars().count()) / 4).clamp(1, 3);
        if distance <= allowed && best.is_none_or(|(held, _)| distance < held) {
            best = Some((distance, name));
        }
    }
    best.map(|(_, name)| name)
}

/// The number of single-letter changes (a letter added, removed or changed, or two next to each other swapped) from one word to
/// the other.
fn distance(a: &str, b: &str) -> usize {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    let mut rows = vec![vec![0usize; b.len() + 1]; a.len() + 1];
    for (i, row) in rows.iter_mut().enumerate() {
        row[0] = i;
    }
    for (j, cell) in rows[0].iter_mut().enumerate() {
        *cell = j;
    }
    for i in 1..=a.len() {
        for j in 1..=b.len() {
            let same = usize::from(a[i - 1] != b[j - 1]);
            let mut best = (rows[i - 1][j] + 1)
                .min(rows[i][j - 1] + 1)
                .min(rows[i - 1][j - 1] + same);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                best = best.min(rows[i - 2][j - 2] + 1);
            }
            rows[i][j] = best;
        }
    }
    rows[a.len()][b.len()]
}

#[cfg(test)]
mod tests {
    use super::*;
    use coqui_acp_api::guatiao::{FromValue, ToValue};

    #[derive(ToValue, FromValue, Schema)]
    #[map(crate = ::coqui_acp_api::guatiao)]
    struct Inner {
        listen: Option<String>,
        max_peers: Option<u32>,
    }

    #[derive(ToValue, FromValue, Schema)]
    #[map(crate = ::coqui_acp_api::guatiao)]
    struct Outer {
        #[map(default)]
        working_roots: Vec<String>,
        inner: Option<Inner>,
    }

    #[test]
    fn a_slip_of_the_keys_is_told_by_the_declared_key() {
        assert_eq!(
            nearest::<Outer>("", "working_root").as_deref(),
            Some("working_roots")
        );
        assert_eq!(
            nearest::<Outer>("inner", "lisen").as_deref(),
            Some("listen")
        );
        assert_eq!(
            nearest::<Outer>("inner", "listne").as_deref(),
            Some("listen")
        );
        assert_eq!(
            nearest::<Outer>("inner", "max-peers").as_deref(),
            Some("max_peers")
        );
    }

    #[derive(ToValue, FromValue, Schema)]
    #[map(crate = ::coqui_acp_api::guatiao)]
    struct Listed {
        #[map(default)]
        members: Vec<Inner>,
        openers: Option<Vec<Inner>>,
    }

    #[test]
    fn a_slip_inside_a_list_entry_is_told_by_the_declared_key() {
        assert_eq!(
            nearest::<Listed>("members[0]", "lisen").as_deref(),
            Some("listen")
        );
        assert_eq!(
            nearest::<Listed>("openers[3]", "max-peer").as_deref(),
            Some("max_peers")
        );
        assert_eq!(nearest::<Listed>("members[0]", "zzz"), None);
    }

    #[test]
    fn a_position_in_a_list_is_kept_and_its_field_follows_a_dot() {
        assert_eq!(
            dotted("host.roles[r]members[0]acount"),
            "host.roles.r.members[0].acount"
        );
        assert_eq!(dotted("host.origins[2]"), "host.origins[2]");
        assert_eq!(dotted("a[0][1]b"), "a[0][1].b");
    }

    #[test]
    fn a_name_is_told_by_the_names_beside_it() {
        let names = ["Claude", "Codex"];
        assert_eq!(nearest_of("claudee", names.into_iter()), Some("Claude"));
        assert_eq!(nearest_of("zzzzzz", names.into_iter()), None);
    }

    #[test]
    fn nothing_is_told_when_nothing_is_near() {
        assert_eq!(nearest::<Outer>("inner", "zzz"), None);
        assert_eq!(nearest::<Outer>("inner", "sk-ant-oat01-SECRETSECRET"), None);
        assert_eq!(nearest::<Outer>("nowhere", "listen"), None);
    }

    #[test]
    fn the_sentence_never_holds_the_key() {
        let said = unknown_with::<Outer>("a setting this host does not know", "inner", "lisen");
        assert_eq!(
            said,
            "a setting this host does not know; did you mean `listen`?"
        );
        assert!(!said.contains("lisen"));
        let said = unknown_with::<Outer>(
            "a setting this host does not know",
            "inner",
            "sk-ant-oat01-SECRETSECRET",
        );
        assert_eq!(said, "a setting this host does not know");
    }
}
