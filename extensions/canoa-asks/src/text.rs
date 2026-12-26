//! The text an agent writes is data: it is refused when it holds what hides or reorders text, and cut by the sizes `[host.services.asks]`
//! names. What the person writes is theirs and is kept as it is.

/// What a field may hold.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shape {
    /// One line: no line break.
    Line,
    /// Lines of text: line breaks and tabs are text.
    Lines,
}

/// The first character of `text` that hides or reorders it, for a field of `shape`: a control character (a line break and a tab in
/// `Lines` are text), a zero-width or direction mark, a soft hyphen, a byte-order mark or a tag character.
#[must_use]
pub fn hidden(text: &str, shape: Shape) -> Option<char> {
    text.chars().find(|&c| {
        if matches!(c, '\n' | '\t' | '\r') {
            return shape == Shape::Line;
        }
        c.is_control()
            || matches!(
                c,
                '\u{00AD}'
                    | '\u{061C}'
                    | '\u{180E}'
                    | '\u{200B}'..='\u{200F}'
                    | '\u{202A}'..='\u{202E}'
                    | '\u{2060}'..='\u{2064}'
                    | '\u{2066}'..='\u{206F}'
                    | '\u{FEFF}'
                    | '\u{FFF9}'..='\u{FFFB}'
                    | '\u{E0000}'..='\u{E007F}'
            )
    })
}

/// Why `text` of the field `field` is not taken, in words an agent can act on; `None` when it is.
#[must_use]
pub fn problem(field: &str, text: &str, shape: Shape, max_bytes: u64) -> Option<(bool, String)> {
    if let Some(found) = hidden(text, shape) {
        return Some((
            true,
            format!(
                "{field} holds the character U+{:04X}, which hides or reorders text, or a line break where there is one line. Write it \
                 without",
                u32::from(found)
            ),
        ));
    }
    if u64::try_from(text.len()).unwrap_or(u64::MAX) > max_bytes {
        return Some((
            false,
            format!("{field} is longer than {max_bytes} bytes: say it shorter"),
        ));
    }
    None
}

/// Whether `text` says something: it holds a character that is not white space.
#[must_use]
pub fn says(text: &str) -> bool {
    text.chars().any(|c| !c.is_whitespace())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_hides_or_reorders_text_is_found() {
        for bad in [
            "a\u{202E}b",
            "a\u{200B}b",
            "a\u{0007}b",
            "a\u{E0041}b",
            "\u{FEFF}a",
            "a\u{2066}b",
        ] {
            assert!(hidden(bad, Shape::Lines).is_some(), "{bad:?}");
        }
        assert_eq!(hidden("plain, é, 日本, 🙂", Shape::Line), None);
    }

    #[test]
    fn a_line_break_is_text_in_lines_and_a_refusal_in_a_line() {
        assert_eq!(hidden("a\nb\tc", Shape::Lines), None);
        assert_eq!(hidden("a\nb", Shape::Line), Some('\n'));
    }

    #[test]
    fn a_long_text_is_refused_naming_the_field_and_the_size() {
        let (hides, why) = problem("title", &"x".repeat(300), Shape::Line, 256).unwrap();
        assert!(!hides);
        assert!(why.contains("title") && why.contains("256"));
        assert!(problem("title", "short", Shape::Line, 256).is_none());
    }
}
