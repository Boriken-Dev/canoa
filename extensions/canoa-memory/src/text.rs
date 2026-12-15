//! What the contract says of text: the words of a text (search and ranking), the characters `memory_write` refuses, and the
//! one-line and size rules of a record's fields.

use crate::pictographic::EXTENDED_PICTOGRAPHIC;

/// The words of `text`: its maximal runs of Alphabetic characters and of numbers (General_Category Nd, Nl, No), each lower-cased
/// whole (the full mapping, Final_Sigma applied within the word). Everything else separates words.
#[must_use]
pub fn words(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut current = String::new();
    for c in text.chars() {
        if c.is_alphabetic() || c.is_numeric() {
            current.push(c);
        } else if !current.is_empty() {
            out.push(current.to_lowercase());
            current.clear();
        }
    }
    if !current.is_empty() {
        out.push(current.to_lowercase());
    }
    out
}

/// The distinct words of `text`, in the order they are first written.
#[must_use]
pub fn terms_of(text: &str) -> Vec<String> {
    let mut seen: Vec<String> = Vec::new();
    for word in words(text) {
        if !seen.contains(&word) {
            seen.push(word);
        }
    }
    seen
}

/// Every code point `memory_write` refuses, as inclusive ranges, whatever surrounds it (the emoji exceptions are in
/// [`refused_at`]).
const HIDDEN: [(u32, u32); 15] = [
    (0x00AD, 0x00AD),
    (0x061C, 0x061C),
    (0x115F, 0x1160),
    (0x180E, 0x180E),
    (0x200B, 0x200F),
    (0x202A, 0x202E),
    (0x2060, 0x2064),
    (0x2066, 0x2069),
    (0x20E3, 0x20E3),
    (0x3164, 0x3164),
    (0xFE00, 0xFE0F),
    (0xFEFF, 0xFEFF),
    (0xFFA0, 0xFFA0),
    (0xE0000, 0xE007F),
    (0xE0100, 0xE01EF),
];

const VARIATION_TEXT: u32 = 0xFE0E;
const VARIATION_EMOJI: u32 = 0xFE0F;
const JOINER: u32 = 0x200D;
const KEYCAP: u32 = 0x20E3;
const SKIN_TONES: (u32, u32) = (0x1F3FB, 0x1F3FF);

fn in_ranges(code: u32, ranges: &[(u32, u32)]) -> bool {
    ranges
        .iter()
        .any(|&(low, high)| low <= code && code <= high)
}

fn pictographic(code: u32) -> bool {
    in_ranges(code, EXTENDED_PICTOGRAPHIC)
}

fn keycap_base(c: char) -> bool {
    c.is_ascii_digit() || c == '#' || c == '*'
}

/// Whether the character at `at` of `chars` is refused: in the hidden set, and not one of the three emoji exceptions (a variation
/// selector after a pictograph or in a keycap, the keycap itself, a joiner between two pictographs), which are decided from the
/// code points around it alone.
fn refused_at(chars: &[char], at: usize) -> bool {
    let code = u32::from(chars[at]);
    if !in_ranges(code, &HIDDEN) {
        return false;
    }
    let before = at.checked_sub(1).map(|i| u32::from(chars[i]));
    let after = chars.get(at + 1).map(|c| u32::from(*c));
    match code {
        VARIATION_TEXT | VARIATION_EMOJI => {
            if before.is_some_and(pictographic) {
                return false;
            }
            let keycap = code == VARIATION_EMOJI
                && at > 0
                && keycap_base(chars[at - 1])
                && after == Some(KEYCAP);
            !keycap
        }
        KEYCAP => !(at > 1 && before == Some(VARIATION_EMOJI) && keycap_base(chars[at - 2])),
        JOINER => {
            let (Some(before), Some(after)) = (before, after) else {
                return true;
            };
            if !pictographic(after) {
                return true;
            }
            if pictographic(before) {
                return false;
            }
            let between =
                before == VARIATION_EMOJI || (SKIN_TONES.0 <= before && before <= SKIN_TONES.1);
            !(between && at > 1 && pictographic(u32::from(chars[at - 2])))
        }
        _ => true,
    }
}

/// The first hidden character of `text`: its code point.
#[must_use]
pub fn first_hidden(text: &str) -> Option<u32> {
    let chars: Vec<char> = text.chars().collect();
    (0..chars.len())
        .find(|&at| refused_at(&chars, at))
        .map(|at| u32::from(chars[at]))
}

/// Whether `text` is blank: empty, or only White_Space characters.
#[must_use]
pub fn blank(text: &str) -> bool {
    text.chars().all(char::is_whitespace)
}

/// Whether `text` is a name as a title or a topic is: not blank, at most `max` bytes, no control character.
#[must_use]
pub fn is_name(text: &str, max: usize) -> bool {
    !blank(text) && text.len() <= max && !text.chars().any(char::is_control)
}

/// `text` cut to at most `max` bytes at a character boundary.
#[must_use]
pub fn cut_bytes(text: &str, max: usize) -> &str {
    if text.len() <= max {
        return text;
    }
    let mut end = max;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_split_on_everything_that_is_not_a_letter_or_a_number() {
        assert_eq!(
            words("api-gateway.example.com:8443 snake_case"),
            ["api", "gateway", "example", "com", "8443", "snake", "case"]
        );
        assert_eq!(terms_of("a b a B"), ["a", "b"]);
    }

    #[test]
    fn a_heart_a_family_and_a_keycap_are_written_but_a_bare_joiner_is_not() {
        assert_eq!(first_hidden("\u{2764}\u{FE0F}"), None);
        assert_eq!(
            first_hidden("\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}"),
            None
        );
        assert_eq!(first_hidden("1\u{FE0F}\u{20E3}"), None);
        assert_eq!(first_hidden("a\u{200D}b"), Some(0x200D));
        assert_eq!(first_hidden("1\u{FE0F}"), Some(0xFE0F));
        assert_eq!(first_hidden("x\u{00AD}"), Some(0xAD));
    }

    #[test]
    fn a_cut_never_splits_a_character() {
        assert_eq!(cut_bytes("aé", 2), "a");
        assert_eq!(cut_bytes("aé", 3), "aé");
    }
}
