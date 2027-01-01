//! Data that crosses a provider boundary is a typed struct, and only pass-through data stays open (known fields plus a named
//! extras map, never a bare `Value`). This ratchet counts the places that build or read JSON by hand, per file and rule, in
//! `typed_boundaries.txt`: a count may not rise, a new file may not have any, and a count that fell is written down in the
//! same commit, so the baseline only goes down. `CANOA_WRITE_TYPED_BASELINE=1` rewrites it from the tree.
//!
//! A place that has to stay open carries `// typed-boundary: free-form <reason>` on its line or the line above (above a `fn`,
//! the whole function). The reason is required, and a comment that covers nothing fails.
//! A file devoted to translating an external API can start with `// typed-boundary: outside-format <API>`.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    clippy::indexing_slicing,
    clippy::string_slice,
    reason = "a text scanner over ASCII-delimited source"
)]

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

const JSON_MACRO: &str = "json_macro";
const JSON_PARSE: &str = "json_parse";
const VALUE_SIG: &str = "value_sig";
const KEY_READ: &str = "key_read";
const JSON_FMT: &str = "json_fmt";
const STRING_SLOT: &str = "string_slot";

/// The parts of `canoa-host`'s `src` that sit on a provider boundary, by path prefix; a file that holds a `#[provider(`
/// attribute or an `impl` of a kind's trait is on it too. Every file of `canoa` and of the extensions is.
const BOUNDARY: [&str; 17] = [
    "control/",
    "history/stores.rs",
    "services.rs",
    "layers.rs",
    "secrets/",
    "notify/",
    "approve/",
    "store/",
    "accounts/",
    "settings_sections/",
    "panel_tabs.rs",
    "file_viewers.rs",
    "speech_scripts.rs",
    "profile/items.rs",
    "gateways/",
    "content/",
    "contributions/",
];

/// Argument names of a kind's slot that must not be a string: they carry JSON text.
const STRING_NAMES: [&str; 11] = [
    "json",
    "params",
    "arguments",
    "result",
    "settings",
    "fields",
    "values",
    "options",
    "schema",
    "form",
    "document",
];

const MARKER: &str = "typed-boundary:";

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
}

fn is_ident(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_'
}

/// Whether a `serde_json::from_*` call, given the text after its name, decodes into an untyped value: no `::<T>` (the
/// type is inferred and may be `Value`) or a `T` that is `Value` or a map of values.
fn untyped_target(after: &[u8]) -> bool {
    let Some(rest) = after.strip_prefix(b"::<") else {
        return true;
    };
    let end = rest.iter().position(|b| *b == b'>').unwrap_or(rest.len());
    let named = String::from_utf8_lossy(&rest[..end]);
    let last = named.rsplit("::").next().unwrap_or("").trim();
    last == "Value" || last.starts_with("Map") || last == "_"
}

/// The source with comments blanked (`code`) and with string and character contents blanked as well (`skeleton`); both keep
/// every newline and the length of every line, so a position in one is the position in the other.
fn mask(text: &str) -> (Vec<u8>, Vec<u8>) {
    let bytes = text.as_bytes();
    let mut code = bytes.to_vec();
    let mut skeleton = bytes.to_vec();
    let blank = |buffer: &mut Vec<u8>, from: usize, to: usize| {
        for byte in &mut buffer[from..to] {
            if *byte != b'\n' {
                *byte = b' ';
            }
        }
    };
    let n = bytes.len();
    let mut i = 0;
    while i < n {
        let byte = bytes[i];
        if byte == b'/' && bytes.get(i + 1) == Some(&b'/') {
            let end = bytes[i..]
                .iter()
                .position(|b| *b == b'\n')
                .map_or(n, |p| i + p);
            blank(&mut code, i, end);
            blank(&mut skeleton, i, end);
            i = end;
        } else if byte == b'/' && bytes.get(i + 1) == Some(&b'*') {
            let mut depth = 0usize;
            let mut j = i;
            while j < n {
                if bytes[j] == b'/' && bytes.get(j + 1) == Some(&b'*') {
                    depth += 1;
                    j += 2;
                } else if bytes[j] == b'*' && bytes.get(j + 1) == Some(&b'/') {
                    depth -= 1;
                    j += 2;
                    if depth == 0 {
                        break;
                    }
                } else {
                    j += 1;
                }
            }
            blank(&mut code, i, j);
            blank(&mut skeleton, i, j);
            i = j;
        } else if byte == b'r'
            && (i == 0
                || !is_ident(bytes[i - 1])
                || (bytes[i - 1] == b'b' && (i < 2 || !is_ident(bytes[i - 2]))))
            && raw_open(bytes, i).is_some()
        {
            let (hashes, start) = raw_open(bytes, i).unwrap_or((0, i + 1));
            let mut close = vec![b'"'];
            close.extend(std::iter::repeat_n(b'#', hashes));
            let end = find(bytes, start, &close).map_or(n, |p| p + close.len());
            blank(
                &mut skeleton,
                start,
                end.saturating_sub(close.len()).max(start),
            );
            i = end;
        } else if byte == b'"' {
            let mut j = i + 1;
            while j < n && bytes[j] != b'"' {
                j += if bytes[j] == b'\\' { 2 } else { 1 };
            }
            let end = j.min(n);
            blank(&mut skeleton, i + 1, end);
            i = end + 1;
        } else if byte == b'\'' {
            i = match char_literal_end(bytes, i) {
                Some(end) => {
                    blank(&mut skeleton, i + 1, end - 1);
                    end
                }
                None => i + 1,
            };
        } else {
            i += 1;
        }
    }
    (code, skeleton)
}

/// `(hashes, first byte of the contents)` when a raw string opens at `at` (`r"`, `r#"`).
fn raw_open(bytes: &[u8], at: usize) -> Option<(usize, usize)> {
    let mut j = at + 1;
    while bytes.get(j) == Some(&b'#') {
        j += 1;
    }
    (bytes.get(j) == Some(&b'"')).then_some((j - at - 1, j + 1))
}

fn find(bytes: &[u8], from: usize, needle: &[u8]) -> Option<usize> {
    bytes
        .get(from..)?
        .windows(needle.len())
        .position(|w| w == needle)
        .map(|p| p + from)
}

/// The end (past the closing quote) of a character literal at `at`, or `None` for a lifetime.
fn char_literal_end(bytes: &[u8], at: usize) -> Option<usize> {
    match *bytes.get(at + 1)? {
        b'\\' => (at + 3..(at + 14).min(bytes.len()))
            .find(|j| bytes[*j] == b'\'')
            .map(|j| j + 1),
        first if first >= 0x80 => (at + 2..(at + 6).min(bytes.len()))
            .find(|j| bytes[*j] == b'\'')
            .map(|j| j + 1),
        _ => (bytes.get(at + 2) == Some(&b'\'')).then_some(at + 3),
    }
}

/// Where the item that starts at `from` ends: past its body's closing brace, or past the `;` of one with none.
fn item_end(skeleton: &[u8], from: usize) -> usize {
    let mut depth = 0i32;
    let mut i = from;
    while i < skeleton.len() {
        match skeleton[i] {
            b'(' | b'[' => depth += 1,
            b')' | b']' => depth -= 1,
            b';' if depth <= 0 => return i + 1,
            b'{' if depth <= 0 => {
                let mut braces = 0i32;
                while i < skeleton.len() {
                    match skeleton[i] {
                        b'{' => braces += 1,
                        b'}' => {
                            braces -= 1;
                            if braces == 0 {
                                return i + 1;
                            }
                        }
                        _ => {}
                    }
                    i += 1;
                }
                return skeleton.len();
            }
            _ => {}
        }
        i += 1;
    }
    skeleton.len()
}

fn blank_range(buffers: &mut [&mut Vec<u8>], from: usize, to: usize) {
    for buffer in buffers {
        for byte in &mut buffer[from..to] {
            if *byte != b'\n' {
                *byte = b' ';
            }
        }
    }
}

fn line_of(starts: &[usize], offset: usize) -> usize {
    starts.partition_point(|start| *start <= offset) - 1
}

/// The offsets of each occurrence of `word` in `text` that is not part of a longer identifier.
fn words(text: &[u8], word: &str) -> Vec<usize> {
    let word = word.as_bytes();
    let mut found = Vec::new();
    let mut from = 0;
    while let Some(at) = find(text, from, word) {
        let before = at == 0 || !is_ident(text[at - 1]);
        let after = text.get(at + word.len()).is_none_or(|b| !is_ident(*b));
        if before && after {
            found.push(at);
        }
        from = at + word.len();
    }
    found
}

/// What one file holds: its counts per rule, and what is wrong with its exemptions.
#[derive(Debug, Default, PartialEq, Eq)]
struct Scan {
    counts: BTreeMap<&'static str, usize>,
    problems: Vec<String>,
}

/// Counts the hand-built JSON of one source file. `boundary` says the file sits on a provider boundary, where a `Value` in a
/// function signature counts.
fn scan(text: &str, boundary: bool) -> Scan {
    let (mut code, mut skeleton) = mask(text);
    let mut starts = vec![0usize];
    starts.extend(
        text.bytes()
            .enumerate()
            .filter(|(_, byte)| *byte == b'\n')
            .map(|(at, _)| at + 1),
    );
    // Items under `#[cfg(test)]` are not provider code.
    let mut removed = vec![false; starts.len()];
    for marker in ["#[cfg(test)]", "#[cfg(all(test"] {
        for at in words_after_hash(&skeleton, marker) {
            let end = item_end(&skeleton, at + marker.len());
            let (first, last) = (
                line_of(&starts, at),
                line_of(&starts, end.saturating_sub(1)),
            );
            removed[first..=last].fill(true);
            blank_range(&mut [&mut code, &mut skeleton], at, end);
        }
    }
    let mut hits: Vec<(usize, &'static str)> = Vec::new();

    for at in words(&skeleton, "json") {
        let rest = &skeleton[at + 4..];
        if rest.first() == Some(&b'!') && matches!(rest.get(1), Some(b'(' | b'[' | b'{')) {
            hits.push((line_of(&starts, at), JSON_MACRO));
        }
    }
    // Parsing into an untyped value is counted; decoding into a named type (`from_value::<ToolCall>`) and serializing a
    // typed value are what a boundary should do, so neither is.
    for name in ["from_str", "from_slice", "from_value", "from_reader"] {
        let needle = format!("serde_json::{name}");
        let mut from = 0;
        while let Some(at) = find(&skeleton, from, needle.as_bytes()) {
            from = at + needle.len();
            if skeleton.get(from).is_some_and(|b| is_ident(*b)) {
                continue;
            }
            if untyped_target(&skeleton[from..]) {
                hits.push((line_of(&starts, at), JSON_PARSE));
            }
        }
    }
    if boundary {
        for fn_at in words(&skeleton, "fn") {
            if skeleton.get(fn_at + 2) != Some(&b' ') {
                continue;
            }
            let mut depth = 0i32;
            let mut end = fn_at;
            while end < skeleton.len() {
                match skeleton[end] {
                    b'(' | b'[' => depth += 1,
                    b')' | b']' => depth -= 1,
                    b'{' | b';' if depth <= 0 => break,
                    _ => {}
                }
                end += 1;
            }
            for at in words(&skeleton[fn_at..end], "Value") {
                hits.push((line_of(&starts, fn_at + at), VALUE_SIG));
            }
        }
    }
    for (index, line) in String::from_utf8_lossy(&code).lines().enumerate() {
        let skeleton_line =
            String::from_utf8_lossy(&skeleton[starts[index]..starts[index] + line.len()])
                .into_owned();
        if [
            "as_str",
            "as_u64",
            "as_i64",
            "as_f64",
            "as_bool",
            "as_array",
            "as_object",
        ]
        .iter()
        .any(|name| !words(skeleton_line.as_bytes(), name).is_empty())
        {
            for _ in key_reads(line.as_bytes()) {
                hits.push((index, KEY_READ));
            }
        }
    }
    // `format!("{{...` and a string that opens `{\"` are JSON written as text.
    let mut from = 0;
    while let Some(at) = find(&code, from, b"format!") {
        from = at + 7;
        if at > 0 && is_ident(code[at - 1]) {
            continue;
        }
        let mut j = from;
        while code.get(j).is_some_and(|b| b.is_ascii_whitespace()) {
            j += 1;
        }
        if code.get(j) != Some(&b'(') {
            continue;
        }
        j += 1;
        while code.get(j).is_some_and(|b| b.is_ascii_whitespace()) {
            j += 1;
        }
        if code.get(j) == Some(&b'r') {
            j += 1;
            while code.get(j) == Some(&b'#') {
                j += 1;
            }
        }
        if code.get(j) != Some(&b'"') {
            continue;
        }
        j += 1;
        while code.get(j) == Some(&b' ') {
            j += 1;
        }
        if code[j..].starts_with(b"{{") {
            hits.push((line_of(&starts, at), JSON_FMT));
        }
    }
    let mut from = 0;
    while let Some(at) = find(&code, from, b"\"{\\\"") {
        from = at + 4;
        hits.push((line_of(&starts, at), JSON_FMT));
    }

    // Exemptions, from the text as written.
    let mut problems = Vec::new();
    let mut covered = vec![false; hits.len()];
    for (index, raw) in text.lines().enumerate() {
        if removed[index] {
            continue;
        }
        let Some(at) = raw.find(MARKER) else { continue };
        let before = &raw[..at];
        let line_code = &code[starts[index]..starts[index] + raw.len()];
        // Only a comment: the marker's own position is blank once comments are masked.
        if !before.trim_end().ends_with("//")
            && !before.trim_end().ends_with("///")
            && !before.trim_end().ends_with("//!")
        {
            continue;
        }
        if line_code.get(at).is_some_and(|b| *b != b' ') {
            continue;
        }
        let directive = raw[at + MARKER.len()..].trim();
        let (kind, reason) = directive
            .split_once(char::is_whitespace)
            .unwrap_or((directive, ""));
        if !matches!(kind, "free-form" | "outside-format") || reason.trim().is_empty() {
            problems.push(format!(
                "line {}: the exemption needs free-form or outside-format and a reason",
                index + 1
            ));
            continue;
        }
        if kind == "outside-format" {
            if index != 0 || before.trim() != "//" {
                problems.push(format!(
                    "line {}: outside-format must be the first line",
                    index + 1
                ));
            } else if hits.is_empty() {
                problems.push("line 1: the exemption covers nothing".to_owned());
            } else {
                covered.fill(true);
            }
            continue;
        }
        let trailing = !skeleton[starts[index]..starts[index] + raw.len()]
            .iter()
            .all(u8::is_ascii_whitespace);
        let mut target = index;
        if !trailing {
            target += 1;
            while target < starts.len() {
                let end = starts.get(target + 1).copied().unwrap_or(skeleton.len());
                let line = String::from_utf8_lossy(&skeleton[starts[target]..end]);
                let line = line.trim();
                if !line.is_empty() && !line.starts_with("#[") {
                    break;
                }
                target += 1;
            }
        }
        let Some(&begin) = starts.get(target) else {
            problems.push(format!("line {}: the exemption covers nothing", index + 1));
            continue;
        };
        let last = starts.get(target + 1).copied().unwrap_or(skeleton.len());
        let is_fn = !words(&skeleton[begin..last], "fn").is_empty();
        let last_line = if is_fn {
            line_of(&starts, item_end(&skeleton, begin).saturating_sub(1))
        } else {
            target
        };
        let mut any = false;
        for (hit, (line, _)) in hits.iter().enumerate() {
            if (target..=last_line).contains(line) {
                covered[hit] = true;
                any = true;
            }
        }
        if !any {
            problems.push(format!(
                "line {}: the exemption no longer sits on a match: remove it",
                index + 1
            ));
        }
    }
    let mut counts = BTreeMap::new();
    for (hit, (_, rule)) in hits.iter().enumerate() {
        if !covered[hit] {
            *counts.entry(*rule).or_insert(0) += 1;
        }
    }
    Scan { counts, problems }
}

/// Offsets of `marker` in `skeleton` at the start of a line (after blanks).
fn words_after_hash(skeleton: &[u8], marker: &str) -> Vec<usize> {
    let mut found = Vec::new();
    let mut from = 0;
    while let Some(at) = find(skeleton, from, marker.as_bytes()) {
        from = at + marker.len();
        let line_start = skeleton[..at]
            .iter()
            .rposition(|b| *b == b'\n')
            .map_or(0, |p| p + 1);
        if skeleton[line_start..at].iter().all(u8::is_ascii_whitespace) {
            found.push(at);
        }
    }
    found
}

/// The `.get("key")` and `["key"]` reads of one line.
fn key_reads(line: &[u8]) -> Vec<usize> {
    let mut found = Vec::new();
    let key_end = |from: usize| {
        let mut j = from;
        while line.get(j).is_some_and(|b| is_ident(*b)) {
            j += 1;
        }
        (j > from && line.get(j) == Some(&b'"')).then_some(j + 1)
    };
    let mut from = 0;
    while let Some(at) = find(line, from, b".get(\"") {
        from = at + 6;
        if key_end(from).is_some_and(|end| line.get(end) == Some(&b')')) {
            found.push(at);
        }
    }
    let mut from = 0;
    while let Some(at) = find(line, from, b"[\"") {
        from = at + 2;
        let indexes = at > 0 && (is_ident(line[at - 1]) || matches!(line[at - 1], b')' | b']'));
        if indexes && key_end(from).is_some_and(|end| line.get(end) == Some(&b']')) {
            found.push(at);
        }
    }
    found
}

/// `rule` counts of the kinds files: a text argument named for JSON.
fn kind_slots(text: &str) -> usize {
    fn walk(value: &serde_json::Value, count: &mut usize) {
        match value {
            serde_json::Value::Object(map) => {
                let text_typed = matches!(
                    map.get("type").and_then(serde_json::Value::as_str),
                    Some("str" | "text")
                );
                if text_typed
                    && map
                        .get("name")
                        .and_then(serde_json::Value::as_str)
                        .is_some_and(|name| STRING_NAMES.contains(&name))
                {
                    *count += 1;
                }
                for child in map.values() {
                    walk(child, count);
                }
            }
            serde_json::Value::Array(items) => items.iter().for_each(|item| walk(item, count)),
            _ => {}
        }
    }
    let mut count = 0;
    if let Ok(value) = serde_json::from_str::<serde_json::Value>(text) {
        walk(&value, &mut count);
    }
    count
}

fn camel(name: &str) -> String {
    name.split('_')
        .map(|part| {
            let mut chars = part.chars();
            chars
                .next()
                .map(|first| first.to_ascii_uppercase().to_string() + chars.as_str())
                .unwrap_or_default()
        })
        .collect()
}

/// The source files of `dir`, sorted, minus test code (a path part with `test` in it, or beginning `standin` or `echo`).
fn sources(dir: &Path, found: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut entries: Vec<_> = entries.flatten().map(|entry| entry.path()).collect();
    entries.sort();
    for path in entries {
        let name = path
            .file_stem()
            .map(|n| n.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        if name.contains("test") || name.starts_with("standin") || name.starts_with("echo") {
            continue;
        }
        if path.is_dir() {
            sources(&path, found);
        } else if path.extension().is_some_and(|extension| extension == "rs") {
            found.push(path);
        }
    }
}

fn relative(path: &Path) -> String {
    let base = root().canonicalize().unwrap_or_else(|_| root());
    let path = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    path.strip_prefix(&base)
        .unwrap_or(&path)
        .to_string_lossy()
        .replace('\\', "/")
        .trim_start_matches("//?/")
        .to_string()
}

/// `(file, rule) -> count` for the tree, and the problems of its exemptions.
fn measure() -> (BTreeMap<(String, String), usize>, Vec<String>) {
    let root = root();
    let include = root.join("crates").join("canoa").join("include");
    let mut kinds = Vec::new();
    let mut result = BTreeMap::new();
    let mut problems = Vec::new();
    let mut files: Vec<PathBuf> = Vec::new();
    if let Ok(entries) = fs::read_dir(&include) {
        let mut entries: Vec<_> = entries.flatten().map(|entry| entry.path()).collect();
        entries.sort();
        for path in entries {
            let name = path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            if !name.ends_with(".kinds.json") {
                continue;
            }
            let text = fs::read_to_string(&path).unwrap_or_default();
            if let Ok(value) = serde_json::from_str::<serde_json::Value>(&text) {
                for kind in value["kinds"].as_array().into_iter().flatten() {
                    if let Some(name) = kind["name"].as_str() {
                        kinds.push(camel(name));
                    }
                }
            }
            let count = kind_slots(&text);
            if count > 0 {
                result.insert((relative(&path), STRING_SLOT.to_string()), count);
            }
        }
    }
    sources(&root.join("crates").join("canoa").join("src"), &mut files);
    let host_src = root.join("crates").join("canoa-host").join("src");
    sources(&host_src, &mut files);
    let mut extensions: Vec<_> = fs::read_dir(root.join("extensions"))
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path().join("src"))
        .collect();
    extensions.sort();
    for src in &extensions {
        sources(src, &mut files);
    }
    for path in files {
        let text = fs::read_to_string(&path).unwrap_or_default();
        let name = relative(&path);
        let boundary = match name.strip_prefix("crates/canoa-host/src/") {
            Some(inside) => {
                BOUNDARY.iter().any(|prefix| inside.starts_with(prefix))
                    || text.contains("#[provider(")
                    || kinds
                        .iter()
                        .any(|kind| text.contains(&format!(" {kind} for ")))
            }
            None => true,
        };
        let scanned = scan(&text, boundary);
        for (rule, count) in scanned.counts {
            result.insert((name.clone(), rule.to_string()), count);
        }
        problems.extend(
            scanned
                .problems
                .into_iter()
                .map(|problem| format!("{name}: {problem}")),
        );
    }
    (result, problems)
}

fn baseline_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("typed_boundaries.txt")
}

fn write_baseline(counts: &BTreeMap<(String, String), usize>) -> String {
    let mut text = String::from(
        "# Hand-built JSON per file and rule (tests/typed_boundaries.rs). Lower a count in the commit that removes the place;\n\
         # regenerate with CANOA_WRITE_TYPED_BASELINE=1 cargo test -p canoa-host --test typed_boundaries.\n",
    );
    for ((file, rule), count) in counts {
        text.push_str(&format!("{file} {rule} {count}\n"));
    }
    text
}

fn read_baseline(text: &str) -> BTreeMap<(String, String), usize> {
    text.lines()
        .filter(|line| !line.starts_with('#') && !line.trim().is_empty())
        .filter_map(|line| {
            let mut parts = line.split_whitespace();
            let (file, rule, count) = (parts.next()?, parts.next()?, parts.next()?);
            Some(((file.to_string(), rule.to_string()), count.parse().ok()?))
        })
        .collect()
}

#[test]
fn hand_built_json_at_provider_boundaries_only_goes_down() {
    let (counts, problems) = measure();
    if std::env::var_os("CANOA_WRITE_TYPED_BASELINE").is_some() {
        assert!(
            problems.is_empty(),
            "fix the exemptions first: {problems:#?}"
        );
        fs::write(baseline_path(), write_baseline(&counts)).expect("write the baseline");
        return;
    }
    assert!(problems.is_empty(), "exemptions: {problems:#?}");
    let baseline =
        read_baseline(&fs::read_to_string(baseline_path()).expect("typed_boundaries.txt"));
    let mut raised = Vec::new();
    let mut lowered = Vec::new();
    for key in counts
        .keys()
        .chain(baseline.keys())
        .collect::<std::collections::BTreeSet<_>>()
    {
        let now = counts.get(key).copied().unwrap_or(0);
        let was = baseline.get(key).copied().unwrap_or(0);
        let line = format!("{} {}: {was} -> {now}", key.0, key.1);
        match now.cmp(&was) {
            std::cmp::Ordering::Greater => raised.push(line),
            std::cmp::Ordering::Less => lowered.push(line),
            std::cmp::Ordering::Equal => {}
        }
    }
    assert!(
        raised.is_empty(),
        "new hand-built JSON at a provider boundary: use a derived struct (known fields and a named extras map for what passes \
         through), or mark a place that has to stay open with `// typed-boundary: free-form <reason>`:\n{}",
        raised.join("\n")
    );
    assert!(
        lowered.is_empty(),
        "fewer than the baseline: lower it in this commit with CANOA_WRITE_TYPED_BASELINE=1 cargo test -p canoa-host --test \
         typed_boundaries:\n{}",
        lowered.join("\n")
    );
}

#[cfg(test)]
mod samples {
    use super::*;

    fn count(text: &str, rule: &str) -> usize {
        scan(text, true).counts.get(rule).copied().unwrap_or(0)
    }

    #[test]
    fn a_json_macro_counts_and_one_in_a_test_module_a_comment_or_a_string_does_not() {
        let text = "fn a() { let v = json!({\"a\": 1}); }\n\
                    // json!({}) in a comment\n\
                    /// let _ = json!(1);\n\
                    fn b() { let s = \"json!(x)\"; }\n\
                    #[cfg(test)]\n\
                    mod tests {\n    fn t() { json!(2); }\n}\n";
        assert_eq!(count(text, JSON_MACRO), 1);
    }

    #[test]
    fn untyped_parses_count_and_typed_decoding_serializing_and_a_longer_name_do_not() {
        let text = "fn a() { serde_json::from_str(s); serde_json::from_value::<Value>(v); \
                    serde_json::from_slice::<serde_json::Map<String, Value>>(b); serde_json::from_str::<X>(s); \
                    serde_json::from_value::<ToolCall>(v); serde_json::to_string(&x); serde_json::to_value(&x); \
                    serde_json::from_str_lossy(); }\n";
        assert_eq!(count(text, JSON_PARSE), 3);
    }

    #[test]
    fn a_value_counts_in_a_signature_of_a_boundary_file_only() {
        let text = "pub fn send(&self, request: &serde_json::Value) -> Result<Value, E> { let v: Value = x; v }\n";
        assert_eq!(count(text, VALUE_SIG), 2);
        assert_eq!(scan(text, false).counts.get(VALUE_SIG), None);
    }

    #[test]
    fn a_key_read_counts_beside_an_as_call_and_an_array_literal_does_not() {
        let text = "fn a() { v.get(\"name\").and_then(Value::as_str); v[\"id\"].as_u64(); let a = [\"x\"]; }\n";
        assert_eq!(count(text, KEY_READ), 2);
    }

    #[test]
    fn json_written_as_text_counts() {
        let text = "fn a() { format!(\"{{\\\"a\\\":{}}}\", 1); format!(\"{}\", 2); let s = \"{\\\"b\\\":1}\"; }\n";
        assert_eq!(count(text, JSON_FMT), 2);
    }

    #[test]
    fn an_exemption_with_a_reason_drops_the_line_and_one_above_a_fn_drops_the_function() {
        let text = "fn a() {\n    // typed-boundary: free-form ACP pass-through\n    let v = json!({});\n    let w = json!({});\n}\n\
                    // typed-boundary: free-form the wire's own envelope\n\
                    fn b() {\n    json!(1);\n    json!(2);\n}\n";
        let scanned = scan(text, true);
        assert_eq!(scanned.problems, Vec::<String>::new());
        assert_eq!(scanned.counts.get(JSON_MACRO), Some(&1));
    }

    #[test]
    fn an_exemption_with_no_reason_or_on_no_match_fails() {
        let bare = scan("// typed-boundary: free-form\nfn a() { json!(1); }\n", true);
        assert_eq!(bare.problems.len(), 1, "{:?}", bare.problems);
        let stale = scan(
            "// typed-boundary: free-form open map\nfn a() { let x = 1; }\n",
            true,
        );
        assert_eq!(stale.problems.len(), 1, "{:?}", stale.problems);
        let wording = scan("// typed-boundary: because\nfn a() { json!(1); }\n", true);
        assert_eq!(wording.problems.len(), 1, "{:?}", wording.problems);
    }

    #[test]
    fn an_outside_format_marker_covers_all_matches() {
        let scanned = scan(
            "// typed-boundary: outside-format Kubernetes API\nfn a(v: Value) { json!(v); }\nfn b() { json!(2); }",
            true,
        );
        assert_eq!(scanned, Scan::default());
    }

    #[test]
    fn an_outside_format_marker_needs_a_reason_a_match_and_the_first_line() {
        for text in [
            "// typed-boundary: outside-format\nfn a() { json!(1); }",
            "// typed-boundary: outside-format Kubernetes API\nfn a() {}",
            "fn a() { json!(1); }\n// typed-boundary: outside-format Kubernetes API",
        ] {
            let scanned = scan(text, true);
            assert_eq!(scanned.problems.len(), 1, "{:?}", scanned.problems);
        }
    }

    #[test]
    fn a_kind_slot_that_is_text_and_named_for_json_counts() {
        let text = r#"{"kinds":[{"slots":[{"args":[{"name":"result","type":"str"},{"name":"place","type":"str"},{"name":"settings","type":"value"}]}]}]}"#;
        assert_eq!(kind_slots(text), 1);
    }
}
