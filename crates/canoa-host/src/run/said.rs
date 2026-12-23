//! What a run's agent says, as the commands that show it print it: data, never something a terminal acts on. A report, a question,
//! an option's name, an artifact's name and a reply reach a terminal with every control character (C0 but the line break and the
//! tab, DEL, C1) and every character that turns the direction of text shown as `\u{...}`; a line of JSON carries the same
//! characters as `\u` escapes, which JSON reads back as they were.

/// Whether `character` is one a terminal could act on, or that turns the order text is shown in.
const fn acts(character: char) -> bool {
    matches!(character,
        '\u{0}'..='\u{8}' | '\u{b}'..='\u{1f}' | '\u{7f}'..='\u{9f}'
        | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
}

/// `text` as a terminal is shown it: each character [`acts`] names written as `\u{HEX}`.
pub(crate) fn shown(text: &str) -> String {
    if !text.chars().any(acts) {
        return text.to_owned();
    }
    let mut out = String::with_capacity(text.len() + 8);
    for character in text.chars() {
        if acts(character) {
            out.push_str(&format!("\\u{{{:x}}}", u32::from(character)));
        } else {
            out.push(character);
        }
    }
    out
}

/// One line of JSON as `serde_json` wrote it, with every character [`acts`] names (which JSON may carry raw: DEL, C1, the
/// direction marks) written as a `\u` escape, so the line holds no such character and reads back the same.
pub(crate) fn json_line(line: &str) -> String {
    if !line.chars().any(acts) {
        return line.to_owned();
    }
    let mut out = String::with_capacity(line.len() + 8);
    for character in line.chars() {
        if acts(character) {
            // Outside a string JSON holds none of these, so each is inside one, where a `\u` escape means the same character.
            out.push_str(&format!("\\u{:04x}", u32::from(character)));
        } else {
            out.push(character);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_terminal_is_shown_no_control_character_and_json_reads_back_the_same() {
        let said =
            "red \u{1b}[31m bell \u{7} c1 \u{9b}2J del \u{7f} turn \u{202e}txt.exe\nnext\tline";
        let text = shown(said);
        assert!(!text.chars().any(acts), "{text}");
        assert!(text.contains("\\u{1b}[31m"), "{text}");
        assert!(text.contains("\nnext\tline"), "{text}");
        let line = json_line(&serde_json::to_string(&said).expect("json"));
        assert!(!line.chars().any(acts), "{line}");
        assert_eq!(
            serde_json::from_str::<String>(&line).expect("read back"),
            said
        );
        assert_eq!(shown("plain"), "plain");
    }
}
