//! Which entries reach the same vault, for the list alone: what two entries reach is shown once, and copies that differ are marked.

use std::collections::HashSet;

use canoa::secret_provider::VaultMark;

/// What each entry listed so far says its names are of, and the names themselves.
#[derive(Default)]
pub(super) struct Ways(Vec<Way>);

struct Way {
    entry: String,
    marks: Vec<VaultMark>,
    names: HashSet<String>,
}

impl Way {
    /// The vault `name` is of: the one with the longest beginning that fits.
    fn of(&self, name: &str) -> Option<&VaultMark> {
        let fit = self
            .marks
            .iter()
            .filter(|mark| name.starts_with(&mark.prefix));
        fit.max_by_key(|mark| mark.prefix.len())
    }
}

impl Ways {
    /// Adds an entry with the vaults it reaches, before its names.
    pub(super) fn way(&mut self, entry: &str, marks: Vec<VaultMark>) {
        self.0.push(Way {
            entry: entry.to_owned(),
            marks,
            names: HashSet::new(),
        });
    }

    /// Takes note of `name` of the entry added last; whether an earlier entry lists the same item of the same vault. One that an
    /// earlier entry reaches and does not list is not hidden.
    pub(super) fn is_shown(&mut self, name: &str) -> bool {
        let Some((last, earlier)) = self.0.split_last_mut() else {
            return false;
        };
        last.names.insert(name.to_owned());
        let Some(mark) = last.of(name) else {
            return false;
        };
        let rest = &name[mark.prefix.len()..];
        earlier.iter().any(|way| {
            way.marks.iter().any(|seen| {
                (&seen.id, &seen.revision) == (&mark.id, &mark.revision)
                    && way.names.contains(&format!("{}{rest}", seen.prefix))
            })
        })
    }

    /// Whether `name` of `entry` is of a vault that another entry has with another content.
    pub(super) fn is_copy(&self, entry: &str, name: &str) -> bool {
        let way = self.0.iter().find(|way| way.entry == entry);
        let Some(mark) = way.and_then(|way| way.of(name)) else {
            return false;
        };
        let mut all = self.0.iter().flat_map(|way| &way.marks);
        all.any(|other| other.id == mark.id && other.revision != mark.revision)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_item_reached_twice_is_shown_once_and_a_copy_that_differs_is_marked() {
        let mut ways = Ways::default();
        ways.way("file", vec![VaultMark::new("", "home", "3")]);
        assert!(!ways.is_shown("mail"));
        let through = vec![
            VaultMark::new("home/", "home", "3"),
            VaultMark::new("old/", "home", "2"),
            VaultMark::new("work/", "work", "1"),
        ];
        ways.way("app", through);
        assert!(ways.is_shown("home/mail"));
        // The entry before this one holds the vault and does not list this item, so this is the only place it is seen.
        assert!(!ways.is_shown("home/logon"));
        for name in ["old/mail", "work/mail", "homely/mail"] {
            assert!(!ways.is_shown(name), "{name}");
        }
        assert!(ways.is_copy("file", "mail") && ways.is_copy("app", "old/mail"));
        assert!(!ways.is_copy("app", "work/mail") && !ways.is_copy("app", "homely/mail"));
        assert!(!ways.is_copy("nobody", "mail"));
    }
}
