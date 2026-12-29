//! Which entries reach the same vault, for the list alone: a vault is shown once, and copies of it that differ are marked.

use canoa::secret_provider::VaultMark;

/// What each entry listed so far says its names are of.
#[derive(Default)]
pub(super) struct Ways(Vec<(String, Vec<VaultMark>)>);

/// Which of the vaults of one entry an earlier entry shows already, as how their names begin.
pub(super) struct Way {
    shown: Vec<String>,
    marks: Vec<VaultMark>,
}

/// The vault `name` is of: the one with the longest beginning that fits.
fn of<'a>(marks: &'a [VaultMark], name: &str) -> Option<&'a VaultMark> {
    let fit = marks.iter().filter(|mark| name.starts_with(&mark.prefix));
    fit.max_by_key(|mark| mark.prefix.len())
}

impl Ways {
    /// Adds an entry with the vaults it reaches.
    pub(super) fn way(&mut self, entry: &str, marks: Vec<VaultMark>) -> Way {
        let earlier = |mark: &&VaultMark| {
            let mut all = self.0.iter().flat_map(|(_, marks)| marks);
            all.any(|seen| (&seen.id, &seen.revision) == (&mark.id, &mark.revision))
        };
        let shown = marks.iter().filter(earlier);
        let shown = shown.map(|mark| mark.prefix.clone()).collect();
        self.0.push((entry.to_owned(), marks.clone()));
        Way { shown, marks }
    }

    /// Whether an earlier entry shows what `name` names in this one.
    pub(super) fn is_shown(&self, way: &Way, name: &str) -> bool {
        of(&way.marks, name).is_some_and(|mark| way.shown.contains(&mark.prefix))
    }

    /// Whether `name` of `entry` is of a vault that another entry has with another content.
    pub(super) fn is_copy(&self, entry: &str, name: &str) -> bool {
        let marks = self.0.iter().find(|(each, _)| each == entry);
        let Some(mark) = marks.and_then(|(_, marks)| of(marks, name)) else {
            return false;
        };
        let mut all = self.0.iter().flat_map(|(_, marks)| marks);
        all.any(|other| other.id == mark.id && other.revision != mark.revision)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_vault_reached_twice_is_shown_once_and_a_copy_that_differs_is_marked() {
        let mut ways = Ways::default();
        let file = ways.way("file", vec![VaultMark::new("", "home", "3")]);
        let through = vec![
            VaultMark::new("home/", "home", "3"),
            VaultMark::new("old/", "home", "2"),
            VaultMark::new("work/", "work", "1"),
        ];
        let app = ways.way("app", through);
        assert!(!ways.is_shown(&file, "mail"));
        assert!(ways.is_shown(&app, "home/mail"));
        for name in ["old/mail", "work/mail", "homely/mail"] {
            assert!(!ways.is_shown(&app, name), "{name}");
        }
        assert!(ways.is_copy("file", "mail") && ways.is_copy("app", "old/mail"));
        assert!(!ways.is_copy("app", "work/mail") && !ways.is_copy("app", "homely/mail"));
        assert!(!ways.is_copy("nobody", "mail"));
    }
}
