//! `language` on the methods whose answers carry descriptions a person reads.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "tests name what they use from std"
)]

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use serde_json::json;

use super::overlays_tests::{ask, dir};
use super::*;
use crate::store::programs::Programs;
use crate::store::shelf::Shelf;
use crate::words::{DESCRIBED, all, tables, take_language};

struct Rig {
    tmp: std::path::PathBuf,
}

impl Drop for Rig {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.tmp);
    }
}

fn control(rig: &Rig) -> Control {
    let config = rig.tmp.join("canoa.cfg");
    std::fs::write(
        &config,
        "[secrets]
accounts = \"file\"
",
    )
    .expect("a configuration");
    let programs = Programs::new(
        Shelf::unchecked(rig.tmp.join("programs")),
        crate::store::registry::built_in().expect("the built-in stores"),
    );
    Control::open(
        None,
        DEFAULT_MAX_RECORDS,
        DEFAULT_MAX_RECORD_BYTES,
        Vec::new(),
    )
    .expect("opens")
    .with_files(Files::new(
        Some(rig.tmp.clone()),
        Vec::new(),
        Some(config),
        Some(rig.tmp.join("uploads")),
        UploadLimits::default(),
    ))
    .with_stores(Stores::new(Arc::new(programs), Vec::new()))
}

#[test]
fn a_described_call_names_a_language_the_host_says_it_in_and_a_method_without_descriptions_keeps_its_own()
 {
    let rig = Rig {
        tmp: dir("words-call"),
    };
    let control = control(&rig);
    let english = ask(&control, &Caller::Owner, "profile_items/list", json!({}));
    let named = ask(
        &control,
        &Caller::Owner,
        "profile_items/list",
        json!({"language": "xx"}),
    );
    assert_eq!(
        english, named,
        "a language no table has is answered in English"
    );
    assert!(english.get("result").is_some(), "{english}");
    let spanish = ask(
        &control,
        &Caller::Owner,
        "profile_items/list",
        json!({"language": "es-PR"}),
    );
    let titles = |answer: &serde_json::Value| -> Vec<String> {
        answer["result"]["items"]
            .as_array()
            .expect("items")
            .iter()
            .filter_map(|item| item["title"].as_str().map(str::to_owned))
            .collect()
    };
    assert!(titles(&english).contains(&"Access".to_owned()), "{english}");
    assert!(titles(&spanish).contains(&"Acceso".to_owned()), "{spanish}");
    let mut params = json!({"language": "es", "title": "x"});
    assert_eq!(
        take_language("profile_items/list", &mut params).as_deref(),
        Some("es")
    );
    assert!(params.get("language").is_none());
    let mut other = json!({"language": "es"});
    assert_eq!(take_language("speech/voices", &mut other), None);
    assert_eq!(
        other["language"], "es",
        "a voice's language is not the person's"
    );
    let mut voices = json!({"language": "es", "words_language": "en"});
    assert_eq!(
        take_language("speech/voices", &mut voices).as_deref(),
        Some("en")
    );
    assert_eq!(voices["language"], "es");
    let mut none = json!({"language": "es"});
    assert_eq!(take_language("speech/say", &mut none), None);
}

/// Product, program and format names are the same in every language, as are the texts of a program or a vendor outside this
/// repository, which word what they say themselves.
const NAMES: &[&str] = &[
    "Whisper (Candle)",
    "whisper.cpp",
    "Hugging Face",
    "GitHub",
    "GitLab",
    "Gitea",
    "Node.js",
];

/// What each described method answers on a host with nothing set up, with what its answer holds for the person to read.
fn shown_by_method(control: &Control) -> BTreeMap<String, BTreeSet<String>> {
    let mut found = BTreeMap::new();
    for method in DESCRIBED {
        let answer = ask(control, &Caller::Owner, method, json!({}));
        let Some(result) = answer.get("result") else {
            continue;
        };
        let mut shown = canoa::texts::shown(result);
        if *method == "providers/list" {
            // The agents' own rows come from their vendors' libraries, which word what they say; the forms of an entry are the host's.
            shown = canoa::texts::shown(&json!([result["agent_entry"], result["local_agent"]]));
        }
        found.insert((*method).to_owned(), shown);
    }
    found
}

#[test]
fn spanish_says_every_text_the_host_describes_but_the_names_and_examples_nobody_translates() {
    let rig = Rig { tmp: dir("words") };
    let control = control(&rig);
    let table = all().get("es").expect("a Spanish table");
    let mut missing: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut said = 0;
    for (method, shown) in shown_by_method(&control) {
        for text in shown {
            if table.contains_key(&text) {
                said += 1;
            } else if !canoa::texts::is_literal(&text) && !NAMES.contains(&text.as_str()) {
                missing.entry(text).or_default().insert(method.clone());
            }
        }
    }
    let lines: Vec<String> = missing
        .iter()
        .map(|(text, methods)| format!("{text:?} <- {methods:?}"))
        .collect();
    assert!(
        lines.is_empty(),
        "{} texts have no Spanish word:\n{}",
        lines.len(),
        lines.join("\n")
    );
    assert!(
        said > 60,
        "the test saw only {said} texts: is the host answering?"
    );
}

#[test]
fn no_two_tables_say_the_same_text_differently() {
    let mut said: BTreeMap<(String, String), (usize, String)> = BTreeMap::new();
    let mut clashes = Vec::new();
    for (index, table) in tables().into_iter().enumerate() {
        for (tag, words) in table {
            for (english, spoken) in words {
                match said.get(&(tag.clone(), english.clone())) {
                    Some((first, other)) if *other != spoken => clashes.push(format!(
                        "{english:?} in {tag}: table {first} says {other:?}, table {index} says {spoken:?}"
                    )),
                    Some(_) => {}
                    None => {
                        said.insert((tag.clone(), english), (index, spoken));
                    }
                }
            }
        }
    }
    assert!(
        clashes.is_empty(),
        "{}",
        clashes.join(
            "
"
        )
    );
}
