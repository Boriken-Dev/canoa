// Writes lib/src/hidden_ranges.dart, what `showHidden` and `oneLine` judge a character by, and test/hidden_text.json, the
// same ranges, rules and samples for a program in another language, from the Unicode properties of this Node:
// `node tool/hidden_text.mjs`. The rules and the samples are written here and nowhere else; the tests hold the code to the
// file.
import { writeFileSync } from 'node:fs';

const version = '17.0';
if (process.versions.unicode !== version) {
  throw new Error(`Unicode ${version} is wanted, this Node has ${process.versions.unicode}`);
}

// The scripts whose letters a joiner (U+200C, U+200D) shapes: the cursive ones, and those that write conjuncts with a virama.
const joining = [
  'Adlam', 'Ahom', 'Arabic', 'Balinese', 'Batak', 'Bengali', 'Bhaiksuki', 'Brahmi', 'Chakma', 'Cham', 'Devanagari', 'Dives_Akuru',
  'Dogra', 'Grantha', 'Gujarati', 'Gunjala_Gondi', 'Gurmukhi', 'Hanifi_Rohingya', 'Javanese', 'Kaithi', 'Kannada', 'Kharoshthi',
  'Khmer', 'Khojki', 'Khudawadi', 'Lepcha', 'Limbu', 'Mahajani', 'Malayalam', 'Mandaic', 'Manichaean', 'Marchen', 'Masaram_Gondi',
  'Meetei_Mayek', 'Modi', 'Mongolian', 'Multani', 'Myanmar', 'Nandinagari', 'Newa', 'Nko', 'Old_Uyghur', 'Oriya', 'Phags_Pa',
  'Psalter_Pahlavi', 'Rejang', 'Saurashtra', 'Sharada', 'Siddham', 'Sinhala', 'Sogdian', 'Soyombo', 'Sundanese', 'Syloti_Nagri',
  'Syriac', 'Tai_Tham', 'Takri', 'Tamil', 'Telugu', 'Tibetan', 'Tirhuta', 'Zanabazar_Square',
];

// What is in the list, and why: every character the properties give is in one row, and no other.
const listed = [
  ["0000", "0008", "C0 controls"],
  ["000B", "000C", "vertical tab and form feed move the line"],
  ["000D", "000D", "a carriage return writes over its line"],
  ["000E", "001F", "C0 controls; escape starts a terminal's orders"],
  ["007F", "009F", "delete and the C1 controls, next line among them"],
  ["00AD", "00AD", "soft hyphen: two words that look the same differ"],
  ["034F", "034F", "combining grapheme joiner: never drawn"],
  ["061C", "061C", "Arabic letter mark: turns what is beside it"],
  ["115F", "1160", "Hangul fillers: blank letters"],
  ["17B4", "17B5", "Khmer inherent vowels: not drawn, use discouraged"],
  ["180B", "180D", "Mongolian free variation selectors 1 to 3"],
  ["180E", "180E", "Mongolian vowel separator: a gap that may draw as nothing"],
  ["180F", "180F", "Mongolian free variation selector 4"],
  ["200B", "200B", "zero width space"],
  ["200C", "200D", "zero width non-joiner and joiner"],
  ["200E", "200F", "left-to-right and right-to-left marks"],
  ["2028", "2029", "line and paragraph separators break a line of one"],
  ["202A", "202E", "embeddings and overrides reorder what is read"],
  ["2060", "2064", "word joiner and invisible operators"],
  ["2065", "2065", "unassigned, ignorable by default"],
  ["2066", "2069", "bidirectional isolates"],
  ["206A", "206F", "deprecated format characters"],
  ["2800", "2800", "braille blank: a cell with nothing in it"],
  ["3164", "3164", "Hangul filler: a blank letter"],
  ["FE00", "FE0F", "variation selectors 1 to 16 can carry data unseen"],
  ["FEFF", "FEFF", "byte order mark, a zero width space"],
  ["FFA0", "FFA0", "halfwidth Hangul filler: a blank letter"],
  ["FFF0", "FFF8", "unassigned, ignorable by default"],
  ["FFF9", "FFFB", "interlinear annotation hides text between its marks"],
  ["13430", "1343F", "Egyptian hieroglyph format controls: they arrange signs and draw nothing"],
  ["1BCA0", "1BCA3", "shorthand format controls"],
  ["1D159", "1D159", "musical null note head: drawn as nothing"],
  ["1D173", "1D17A", "musical format controls"],
  ["E0000", "E001F", "the deprecated language tag, and unassigned"],
  ["E0020", "E007F", "tag characters spell ASCII text unseen"],
  ["E0080", "E00FF", "unassigned, ignorable by default"],
  ["E0100", "E01EF", "variation selectors 17 to 256 can carry data unseen"],
  ["E01F0", "E0FFF", "unassigned, ignorable by default"],
];

// Where a reader leaves a character of the list as it is.
const rules = [
  ["line_end", "U+000D directly before U+000A.", "a line end of two characters"],
  ["emoji_variation", "U+FE0E or U+FE0F directly after an Extended_Pictographic character.", "chooses how an emoji is drawn"],
  ["keycap", "U+FE0F directly after U+0023, U+002A or U+0030 to U+0039 and directly before U+20E3. U+20E3 is not in the list.", "the keys of a keypad"],
  ["ideograph_variation", "U+E0100 to U+E01EF or U+FE00 to U+FE02 directly after a Unified_Ideograph.", "names are written in registered forms of their ideographs"],
  ["mongolian_variation", "U+180B to U+180D or U+180F directly after a character of General_Category L with Mongolian in its Script_Extensions.", "chooses the form a Mongolian word is spelled with"],
  ["emoji_joiner", "U+200D directly before an Extended_Pictographic character and directly after either an Extended_Pictographic character, or a skin tone (U+1F3FB to U+1F3FF) or U+FE0F that itself directly follows one.", "one picture made of several"],
  ["virama_joiner", "U+200C or U+200D directly after a character of Canonical_Combining_Class 9 (a virama), whatever follows.", "asks for the half or the final form of the consonant before it, at a word's end too"],
  ["script_joiner", "U+200C or U+200D directly between two characters that each have General_Category L or M and a script of joining_scripts in their Script_Extensions.", "shapes the letters of a word"],
  ["heh_joiner", "U+200D directly after U+0647, whatever follows.", "asks for the first form of heh, which stands for the Hijri calendar after a year"],
  ["joining_before", "U+200C directly before a character of General_Category L with a script of joining_scripts in its Script_Extensions, and directly after a character of General_Category Nd, Pe or Pf, U+0022, U+0027, U+2018, U+201C, or a character of General_Category L of the script Latin.", "an ending written apart from a number, a quoted or bracketed word or a foreign one, as Persian writes it"],
  ["flag", "U+E0030 to U+E007F where they are of this whole run: U+1F3F4; two tag small letters (U+E0061 to U+E007A); one to three tag small letters or tag digits (U+E0030 to U+E0039); U+E007F.", "the flag of a part of a country, whose code is at most five characters"],
];

// Looked at, and shown all the same.
const notExceptions = {
  "U+2800": "Braille written in Unicode uses it for its space, and a name of them is blank",
  "U+00AD": "drawn only where a line happens to break, so a name holding it reads as one without it",
  "U+034F": "its uses (sorting, the order of marks in pointed scripture) are specialists'",
  "U+115F U+1160 U+3164 U+FFA0": "modern Korean is written in whole syllables; alone they make a blank name",
  "U+180E": "not a selector: it may draw as nothing, and is marked in Mongolian words too",
  "U+200B": "a place to break a line in Thai and Khmer text, and the commonest way to hide in any other",
  "U+200E U+200F U+061C": "they turn the order of what is beside them; letters of a right-to-left script need none",
};

// What, the text, what `showHidden` makes of it and what `oneLine` does.
const samples = [
  ["plain text", "plain text, caf\u00e9 \u4e2d", "plain text, caf\u00e9 \u4e2d", "plain text, caf\u00e9 \u4e2d"],
  ["controls", "a\u0007b\u001b[31mc\u007f\u0085d", "a<U+0007>b<U+001B>[31mc<U+007F><U+0085>d", "a b [31mc d"],
  ["a name turned round", "safe\u202egpj.exe", "safe<U+202E>gpj.exe", "safegpj.exe"],
  ["marks and isolates", "\u2066a\u2069\u200eb\u200f\u061c", "<U+2066>a<U+2069><U+200E>b<U+200F><U+061C>", "ab"],
  ["line ends and tabs", "one\r\ntwo\rthree\n\tfour\u2028five", "one\r\ntwo<U+000D>three\n\tfour<U+2028>five", "one two three four five"],
  ["spaces of other widths", "  a\u00a0b \u2003 c  ", "  a\u00a0b \u2003 c  ", "a b c"],
  ["hidden in an address", "pay\u00adpal\u200b.\u034fcom", "pay<U+00AD>pal<U+200B>.<U+034F>com", "paypal.com"],
  ["a blank name", "\u3164\u115f\u1160\uffa0", "<U+3164><U+115F><U+1160><U+FFA0>", ""],
  ["a byte order mark and annotation", "\ufeffa\ufff9b\ufffac\ufffb", "<U+FEFF>a<U+FFF9>b<U+FFFA>c<U+FFFB>", "abc"],
  ["a family", "\ud83d\udc68\u200d\ud83d\udc69\u200d\ud83d\udc67", "\ud83d\udc68\u200d\ud83d\udc69\u200d\ud83d\udc67", "\ud83d\udc68\u200d\ud83d\udc69\u200d\ud83d\udc67"],
  ["a joiner after a skin tone", "\ud83d\udc69\ud83c\udffd\u200d\ud83d\udcbb", "\ud83d\udc69\ud83c\udffd\u200d\ud83d\udcbb", "\ud83d\udc69\ud83c\udffd\u200d\ud83d\udcbb"],
  ["a joiner after a selector", "\ud83c\udff3\ufe0f\u200d\ud83c\udf08", "\ud83c\udff3\ufe0f\u200d\ud83c\udf08", "\ud83c\udff3\ufe0f\u200d\ud83c\udf08"],
  ["one selector after an emoji, not two", "\u2764\ufe0f\ufe0f \u00a9\ufe0e", "\u2764\ufe0f<U+FE0F> \u00a9\ufe0e", "\u2764\ufe0f \u00a9\ufe0e"],
  ["a selector after a letter", "a\ufe0f", "a<U+FE0F>", "a"],
  ["keys of a keypad", "1\ufe0f\u20e3 #\ufe0f\u20e3 *\ufe0f\u20e3", "1\ufe0f\u20e3 #\ufe0f\u20e3 *\ufe0f\u20e3", "1\ufe0f\u20e3 #\ufe0f\u20e3 *\ufe0f\u20e3"],
  ["a digit with a selector and no key", "1\ufe0f2", "1<U+FE0F>2", "12"],
  ["a joiner between Latin letters", "ad\u200dmin\u200c", "ad<U+200D>min<U+200C>", "admin"],
  ["a joiner beside an emoji and a letter", "\ud83d\udc68\u200da", "\ud83d\udc68<U+200D>a", "\ud83d\udc68a"],
  ["Persian", "\u0645\u06cc\u200c\u0631\u0648\u0645", "\u0645\u06cc\u200c\u0631\u0648\u0645", "\u0645\u06cc\u200c\u0631\u0648\u0645"],
  ["a non-joiner after a vowel mark", "\u0645\u064e\u200c\u0646", "\u0645\u064e\u200c\u0646", "\u0645\u064e\u200c\u0646"],
  ["Sinhala", "\u0d9a\u0dca\u200d\u0dbb", "\u0d9a\u0dca\u200d\u0dbb", "\u0d9a\u0dca\u200d\u0dbb"],
  ["Devanagari and Bengali", "\u0915\u094d\u200d\u0937 \u09b0\u200d\u09cd\u09af", "\u0915\u094d\u200d\u0937 \u09b0\u200d\u09cd\u09af", "\u0915\u094d\u200d\u0937 \u09b0\u200d\u09cd\u09af"],
  ["two non-joiners in a row", "\u0628\u200c\u200c\u0628", "\u0628<U+200C><U+200C>\u0628", "\u0628\u0628"],
  ["a joiner at the end of a word", "\u0628\u200d.\u0634", "\u0628<U+200D>.\u0634", "\u0628.\u0634"],
  ["a year of the Hijri calendar", "\u06F1\u06F4\u06F0\u06F2 \u0647\u200D.\u0634", "\u06F1\u06F4\u06F0\u06F2 \u0647\u200D.\u0634", "\u06F1\u06F4\u06F0\u06F2 \u0647\u200D.\u0634"],
  ["a second joiner after heh", "\u0647\u200D\u200D", "\u0647\u200D<U+200D>", "\u0647\u200D"],
  ["pointed Hebrew", "\u05e9\u05c1\u05b8\u05dc\u05d5\u05b9\u05dd world", "\u05e9\u05c1\u05b8\u05dc\u05d5\u05b9\u05dd world", "\u05e9\u05c1\u05b8\u05dc\u05d5\u05b9\u05dd world"],
  ["a form of an ideograph", "\u845b\udb40\udd00\u57ce \u4e00\ufe00", "\u845b\udb40\udd00\u57ce \u4e00\ufe00", "\u845b\udb40\udd00\u57ce \u4e00\ufe00"],
  ["a selector of ideographs after a letter", "a\udb40\udd00", "a<U+E0100>", "a"],
  ["a Mongolian form", "\u1820\u180b", "\u1820\u180b", "\u1820\u180b"],
  ["a Mongolian separator", "\u1820\u180e\u1820", "\u1820<U+180E>\u1820", "\u1820\u1820"],
  ["a flag", "\ud83c\udff4\udb40\udc67\udb40\udc62\udb40\udc65\udb40\udc6e\udb40\udc67\udb40\udc7f", "\ud83c\udff4\udb40\udc67\udb40\udc62\udb40\udc65\udb40\udc6e\udb40\udc67\udb40\udc7f", "\ud83c\udff4\udb40\udc67\udb40\udc62\udb40\udc65\udb40\udc6e\udb40\udc67\udb40\udc7f"],
  ["tags with no flag", "x\udb40\udc61\udb40\udc62", "x<U+E0061><U+E0062>", "x"],
  ["a flag with too long a code", "\ud83c\udff4\udb40\udc6f\udb40\udc62\udb40\udc65\udb40\udc79\udb40\udc6d\udb40\udc65\udb40\udc7f", "\ud83c\udff4<U+E006F><U+E0062><U+E0065><U+E0079><U+E006D><U+E0065><U+E007F>", "\ud83c\udff4"],
  ["a flag with no end", "\ud83c\udff4\udb40\udc67\udb40\udc62", "\ud83c\udff4<U+E0067><U+E0062>", "\ud83c\udff4"],
  ["stacked marks", "e\u0301\u0302\u0303\u0304\u0305\u0306x\u0301", "e\u0301\u0302\u0303\u0304\u0305<U+0306>x\u0301", "e\u0301\u0302\u0303\u0304\u0305x\u0301"],
  ["marks are counted on what the line keeps", "e\u0301\u0301\u0301\u0301\u200B\u0301\u0301\u0301\u0301", "e\u0301\u0301\u0301\u0301<U+200B>\u0301\u0301\u0301\u0301", "e\u0301\u0301\u0301\u0301\u0301"],
  ["what a line keeps is judged again", "\u0628\u200D\u180B", "\u0628\u200D<U+180B>", "\u0628"],
  ["a Thai pile", "\u0E01\u0E47\u0E47\u0E47\u0E47\u0E47\u0E47\u0E47", "\u0E01\u0E47\u0E47\u0E47\u0E47\u0E47<U+0E47><U+0E47>", "\u0E01\u0E47\u0E47\u0E47\u0E47\u0E47"],
  ["a ring of keys piled up", "a\u20E3\u20E3\u20E3\u20E3\u20E3\u20E3", "a\u20E3\u20E3\u20E3\u20E3\u20E3<U+20E3>", "a\u20E3\u20E3\u20E3\u20E3\u20E3"],
  ["Hebrew with both accents of Exodus 20:4, five marks on a letter", "\u05DE\u05B4\u05EA\u05BC\u05B7\u05B8\u0591\u0594\u05D7\u05B7\u05EA", "\u05DE\u05B4\u05EA\u05BC\u05B7\u05B8\u0591\u0594\u05D7\u05B7\u05EA", "\u05DE\u05B4\u05EA\u05BC\u05B7\u05B8\u0591\u0594\u05D7\u05B7\u05EA"],
  ["a Tibetan syllable of mantras, five marks on a letter", "\u0F56\u0FB7\u0FB2\u0F71\u0F74\u0F83", "\u0F56\u0FB7\u0FB2\u0F71\u0F74\u0F83", "\u0F56\u0FB7\u0FB2\u0F71\u0F74\u0F83"],
  ["a Persian number with its ending", "\u06F1\u06F2\u200C\u0633\u0627\u0644\u0647", "\u06F1\u06F2\u200C\u0633\u0627\u0644\u0647", "\u06F1\u06F2\u200C\u0633\u0627\u0644\u0647"],
  ["a Latin word with a Persian ending", "PDF\u200C\u0647\u0627", "PDF\u200C\u0647\u0627", "PDF\u200C\u0647\u0627"],
  ["endings after quotes and brackets", "\u00AB\u0646\u00BB\u200C\u0647\u0627 (\u0646)\u200C\u0647\u0627 \"\u0646\"\u200C\u0647\u0627", "\u00AB\u0646\u00BB\u200C\u0647\u0627 (\u0646)\u200C\u0647\u0627 \"\u0646\"\u200C\u0647\u0627", "\u00AB\u0646\u00BB\u200C\u0647\u0627 (\u0646)\u200C\u0647\u0627 \"\u0646\"\u200C\u0647\u0627"],
  ["a Malayalam final consonant in its older spelling", "\u0D05\u0D35\u0D28\u0D4D\u200D \u0D05", "\u0D05\u0D35\u0D28\u0D4D\u200D \u0D05", "\u0D05\u0D35\u0D28\u0D4D\u200D \u0D05"],
  ["a Hindi virama kept visible at a word's end", "\u0915\u094D\u200C.", "\u0915\u094D\u200C.", "\u0915\u094D\u200C."],
  ["a non-joiner between digits", "1\u200C2", "1<U+200C>2", "12"],
  ["a non-joiner that begins a word", "\u200C\u0647\u0627", "<U+200C>\u0647\u0627", "\u0647\u0627"],
  ["a joiner after a digit", "\u06F1\u200D\u0647", "\u06F1<U+200D>\u0647", "\u06F1\u0647"],
  ["braille blanks for a name", "\u2800\u2800", "<U+2800><U+2800>", ""],
  ["a null note head", "a\uD834\uDD59b", "a<U+1D159>b", "ab"],
  ["an Egyptian joiner", "\uD80C\uDC00\uD80D\uDC30\uD80C\uDC01", "\uD80C\uDC00<U+13430>\uD80C\uDC01", "\uD80C\uDC00\uD80C\uDC01"],
  ["another selector after an emoji", "\uD83D\uDE00\uFE05", "\uD83D\uDE00<U+FE05>", "\uD83D\uDE00"],
];

// What `oneLine` makes of a text where its arguments matter: what, the text, `most`, `keepEnd` and the line.
const lineSamples = [
  ["what is looked at is four times what is kept", "a\u200B\u200B\u200B\u200B\u200B\u200Bb", 2, false, "ab"],
  ["more than is looked at is cut, whatever is left out", "a\u200B\u200B\u200B\u200B\u200B\u200B\u200Bb", 2, false, "a\u2026"],
  ["with the end kept, what is looked at is the end", "a\u200B\u200B\u200B\u200B\u200B\u200B\u200Bb", 2, true, "\u2026b"],
  ["the end is kept", "https://a.a.a.evil.test", 9, true, "\u2026evil.test"],
  ["no mark is left on the sign of the cut", "abce\u0301x", 2, true, "\u2026x"],
  ["nothing hidden is left by the cut", "a\uD83D\uDC68\u200D\uD83D\uDC69", 3, false, "a\uD83D\uDC68\u2026"],
  ["all hidden and long", "\u200B\u200B\u200B\u200B\u200B\u200B\u200B\u200B\u200B\u200B\u200B\u200B\u200B\u200B\u200B\u200B\u200B", 4, false, "\u2026"],
];

// Texts of 16-bit units with half of a pair: what, the units, what `showHidden` makes of them and what `oneLine` does.
const unitSamples = [
  ["a high surrogate alone", ["0041", "D800", "0062"], "A<U+D800>b", "Ab"],
  ["a low surrogate alone", ["DC00"], "<U+DC00>", ""],
  ["a pair is one character", ["D83D", "DE00"], "\uD83D\uDE00", "\uD83D\uDE00"],
];

const properties =
  'Default_Ignorable_Code_Point, Bidi_Control, General_Category Cc without U+0009 and U+000A, Zl, Zp, the format '
  + 'controls (Cf) of U+13430 to U+1345F, and by name U+2800, U+FFF9 to U+FFFB and U+1D159';

const stacked = {
  what: 'A reader also shows the marks past the fifth on one character, so that a line cannot be stacked out of its row. Not part of the list.',
  most: 5,
  why: 'Five is the most real words were found to need: Hebrew with both accentuations of Exodus 20:4, and Tibetan syllables of mantras such as bhrum. Other scripts stop at three.',
  rule: 'Characters of General_Category Mn and Me that are not in the list are counted in a row; a character an exception leaves alone does not end the row; any other does. A character of the list is judged by the list alone.',
};

const oneLineRule = {
  most: 160,
  steps: [
    'Take the code points of the text. Where there are more than 4 * most, keep the first 4 * most (keep_end: the last), and call the text long.',
    'Judge them as showHidden does, with the same marks, and make a line of them: what would be shown is left out, but a code point of General_Category Cc, Zl or Zp is a space; each run of spaces and White_Space is one U+0020, and none starts or ends the line.',
    'Judge the line and make it again, until a pass leaves it as it was.',
    'Where the line has at most `most` code points and the text is not long, that is the answer.',
    'Else keep the first `most` code points of the line (keep_end: the last) and do steps 2 and 3 on them; with keep_end also drop, at each pass, the spaces and combining marks (General_Category M) the line starts with.',
    'Add U+2026 after it (keep_end: before it).',
  ],
};

function ranges(has) {
  const found = [];
  let first = -1;
  for (let code = 0; code <= 0x110000; code++) {
    const inside = code <= 0x10ffff && has(String.fromCodePoint(code), code);
    if (inside && first < 0) first = code;
    if (!inside && first >= 0) {
      found.push([first, code - 1]);
      first = -1;
    }
  }
  return found;
}

const match = (pattern) => (char) => pattern.test(char);
const hidden = /[\p{Default_Ignorable_Code_Point}\p{Bidi_Control}\p{Cc}\p{Zl}\p{Zp}]/u;
const isHidden = (char, code) =>
  (hidden.test(char) && code !== 9 && code !== 10) ||
  code === 0x2800 ||
  (code >= 0xfff9 && code <= 0xfffb) ||
  (code >= 0x13430 && code <= 0x1345f && /\p{Cf}/u.test(char)) ||
  code === 0x1d159;
const stackedMark = (char, code) => /[\p{Mn}\p{Me}]/u.test(char) && !isHidden(char, code);
// Canonical_Combining_Class 9, by the order a normalization puts marks in: after one of class 8, before one of class 10.
const virama = (char) =>
  char.normalize('NFD') === char &&
  `a${char}\u3099`.normalize('NFD') === `a\u3099${char}` &&
  `a\u05B0${char}`.normalize('NFD') === `a${char}\u05B0`;
// What may stand before a non-joiner that a letter of a joining script follows.
const beforeNonJoiner = /[\p{Nd}\p{Pe}\p{Pf}"'\u2018\u201C]/u;
const latin = /\p{Script=Latin}/u;
const letter = /[\p{L}\p{M}]/u;
const joiningScript = new RegExp(`[${joining.map((name) => `\\p{Script_Extensions=${name}}`).join('')}]`, 'u');
const mongolian = /\p{Script_Extensions=Mongolian}/u;

const tables = [
  ['The list, as test/hidden_text.json names it.', 'hiddenRanges', ranges(isHidden)],
  ['Extended_Pictographic.', 'pictographicRanges', ranges(match(/\p{Extended_Pictographic}/u))],
  ['Letters and marks (L, M) whose Script_Extensions has a script that joins.',
    'joiningRanges',
    ranges((char) => letter.test(char) && joiningScript.test(char))],
  ['Unified_Ideograph.', 'ideographRanges', ranges(match(/\p{Unified_Ideograph}/u))],
  ['Mongolian letters: L with Mongolian in its Script_Extensions.',
    'mongolianRanges',
    ranges((char) => /\p{L}/u.test(char) && mongolian.test(char))],
  ['Combining marks (M).', 'markRanges', ranges(match(/\p{M}/u))],
  ['The marks that stack (Mn, Me) that are not in the list.', 'stackedRanges', ranges(stackedMark)],
  ['Canonical_Combining_Class 9.', 'viramaRanges', ranges(virama)],
  ['Nd, Pe, Pf, the quotes that close in some language, and the letters of Latin.',
    'beforeNonJoinerRanges',
    ranges((char) => beforeNonJoiner.test(char) || (/\p{L}/u.test(char) && latin.test(char)))],
];

const hex = (code) => code.toString(16).toUpperCase().padStart(4, '0');

// Each as one text of `first-last` in hex, wrapped: a list of numbers would be a line each.
function text(found) {
  const lines = [];
  let line = '';
  for (const [first, last] of found) {
    const word = `${hex(first)}-${hex(last)} `;
    if (line.length + word.length > 72) {
      lines.push(line);
      line = '';
    }
    line += word;
  }
  lines.push(line.trimEnd());
  // As `dart format` leaves it.
  if (lines.length === 1 && lines[0].length < 48) return ` '${lines[0]}'`;
  return `\n${lines.map((each) => `    '${each}'`).join('\n')}`;
}

const out = `// Written by tool/hidden_text.mjs from Unicode ${version}: do not edit.

/// The Unicode version of the ranges here.
const unicodeVersion = '${version}';
${tables
  .map(([what, name, found]) => `
/// ${what}
const ${name} =${text(found)};
`)
  .join('')}`;

const inList = (code) => listed.some(([first, last]) => code >= parseInt(first, 16) && code <= parseInt(last, 16));
const hiddenTable = tables[0][2];
for (let code = 0; code <= 0x10ffff; code++) {
  const found = hiddenTable.some(([first, last]) => code >= first && code <= last);
  if (found !== inList(code)) throw new Error(`U+${hex(code)}: ${found ? 'in the list with no row that says why' : 'in a row and not in the list'}`);
}

// JSON with every character outside printable ASCII written as its escape, so that nothing in the file hides.
const json = (value) =>
  JSON.stringify(value)
    .replace(/\\u([0-9a-f]{4})/g, (_, digits) => `\\u${digits.toUpperCase()}`)
    .replace(/[^ -~]/g, (unit) => `\\u${unit.charCodeAt(0).toString(16).toUpperCase().padStart(4, '0')}`);
// One object on a line, spaced to be read.
const object = (entries) => `{${entries.map(([key, value]) => `${json(key)}: ${json(value)}`).join(', ')}}`;
const each = (lines, indent) => lines.map((line) => `${indent}${line}`).join(',\n');
// Short texts several to a line.
function wrapped(texts, indent) {
  const lines = [];
  let line = '';
  for (const [at, text] of texts.entries()) {
    const word = `${json(text)}${at < texts.length - 1 ? ',' : ''}`;
    if (line && line.length + word.length + 1 > 120) {
      lines.push(line);
      line = '';
    }
    line += line ? ` ${word}` : word;
  }
  lines.push(line);
  return lines.map((each) => `${indent}${each}`).join('\n');
}

const stackedRanges = tables
  .find(([, name]) => name === 'stackedRanges')[2]
  .map(([first, last]) => `${hex(first)}-${hex(last)}`);
const file = `{
  "unicode": ${json(version)},
  "shown_as": "<U+XXXX>: the code point in upper-case hex, four digits or more",

  "dangerous": {
    "what": "Characters that draw nothing, turn the order of a text or act on a screen. A program that refuses such text takes this part alone.",
    "properties": ${json(properties)},
    "ranges": [
${each(listed.map(([first, last, why]) => object([['first', first], ['last', last], ['why', why]])), '      ')}
    ]
  },

  "exceptions": {
    "what": "Where a reader leaves a character of the list as it is. 'Directly' means with nothing between, in code points of the text as given.",
    "rules": [
${each(rules.map(([id, rule, why]) => object([['id', id], ['rule', rule], ['why', why]])), '      ')}
    ],
    "joining_scripts": [
${wrapped(joining, '      ')}
    ],
    "not_exceptions": {
${each(Object.entries(notExceptions).map(([key, why]) => `${json(key)}: ${json(why)}`), '      ')}
    }
  },

  "stacked_marks": {
    "what": ${json(stacked.what)},
    "most": ${stacked.most},
    "why": ${json(stacked.why)},
    "ranges": [
${wrapped(stackedRanges, '      ')}
    ],
    "rule": ${json(stacked.rule)}
  },

  "one_line": {
    "most": ${oneLineRule.most},
    "steps": [
${each(oneLineRule.steps.map(json), '      ')}
    ]
  },

  "samples": [
${each(samples.map(([what, input, shown, line]) => object([['what', what], ['input', input], ['shown', shown], ['line', line]])), '    ')}
  ],

  "line_samples": [
${each(lineSamples.map(([what, input, most, keepEnd, line]) => object([['what', what], ['input', input], ['most', most], ['keep_end', keepEnd], ['line', line]])), '    ')}
  ],

  "utf16_only": {
    "rule": "For a text of 16-bit units only (strings of code points alone cannot hold one): half of a surrogate pair with no other half is shown as <U+D800> and left out of a line. It ends a row of marks.",
    "samples": [
${each(unitSamples.map(([what, units, shown, line]) => object([['what', what], ['units', units], ['shown', shown], ['line', line]])), '      ')}
    ]
  }
}
`;

writeFileSync(new URL('../lib/src/hidden_ranges.dart', import.meta.url), out);
writeFileSync(new URL('../test/hidden_text.json', import.meta.url), file);
for (const [, name, found] of tables) console.log(name, found.length);
