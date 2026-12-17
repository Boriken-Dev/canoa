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
    let registry = crate::store::registry::built_in().expect("the built-in stores");
    let programs = Programs::new(
        Shelf::unchecked(rig.tmp.join("programs")),
        Arc::clone(&registry),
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
    .with_stores(
        Stores::new(Arc::new(programs), Vec::new())
            .with_included_extensions(&registry)
            .with_included_runtimes(&registry)
            .with_home(Some(rig.tmp.join("home"))),
    )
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
    "Bitwarden",
    "Foundry Local",
    "Whisper",
    "Piper",
    "PowerShell",
    "Python",
    "Git Bash",
    "Antigravity",
    "Claude Code",
    "Codex",
    "Grok",
    "OpenCode",
    "Pi",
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
    // The programs the libraries offer: the Store's list of them carries the recipes' own words.
    let answer = ask(
        control,
        &Caller::Owner,
        "store/list",
        json!({"kind": "programs"}),
    );
    found.insert(
        "store/list (programs)".to_owned(),
        canoa::texts::shown(&answer["result"]),
    );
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

#[test]
fn the_offers_of_the_knowledge_work_are_worded_in_the_language_a_call_names() {
    use super::kb_offers::offers;
    use crate::assist::Assist;
    use crate::config::Config;
    use crate::kb_providers::ProviderCatalog;

    let config = Config::from_str_in("", std::path::Path::new("")).expect("parses");
    let assist = Assist::new(
        Vec::new(),
        config.assist.operations.clone(),
        std::time::Duration::from_secs(60),
    );
    let english = offers(&assist, &config, &ProviderCatalog::none(), &json!({})).expect("offers");
    let mut spanish = english.clone();
    crate::words::localize("kb/offers", &mut spanish, "es");
    let titles = |answer: &serde_json::Value| -> Vec<String> {
        answer["operations"]
            .as_array()
            .expect("operations")
            .iter()
            .filter_map(|operation| operation["title"].as_str().map(str::to_owned))
            .collect()
    };
    assert_eq!(
        titles(&english),
        [
            "Answer a prompt",
            "Match by meaning",
            "Put the best first",
            "Turn speech into text",
            "Read text aloud"
        ]
    );
    assert_eq!(
        titles(&spanish),
        [
            "Responder a un prompt",
            "Comparar por significado",
            "Poner lo mejor primero",
            "Convertir la voz en texto",
            "Leer el texto en voz alta"
        ]
    );
    let problem = spanish["operations"][1]["problem"]
        .as_str()
        .expect("a problem");
    assert!(
        problem.starts_with("no hay ningún backend configurado para embed"),
        "{problem}"
    );
    assert_eq!(
        spanish["operations"][1]["id"], "embed",
        "an id is never a word"
    );
    let said = |text: &str| crate::words::localize_message(text, "es");
    assert_eq!(
        said("this host has no such method"),
        "este host no tiene ese método"
    );
    assert_eq!(said("something no table has"), "something no table has");
}

/// What another brand's build calls itself: the texts, written for the default brand, say these instead.
const AGENTS: crate::words::Names<'static> = crate::words::Names {
    name: "Agents",
    program: "agents",
    config_file: "agents.cfg",
};

#[test]
fn a_text_names_the_builds_product_program_and_configuration_file_and_no_longer_name() {
    use crate::words::{WRITTEN, branded};
    for (written, said) in [
        ("Add it to canoa.cfg.", "Add it to agents.cfg."),
        ("Until Canoa closes", "Until Agents closes"),
        ("Canoa's host", "Agents's host"),
        (
            "run `canoa serve` or canoa serve.",
            "run `agents serve` or agents serve.",
        ),
        ("Run canoa", "Run agents"),
        ("(canoa)", "(agents)"),
        (
            "canoa.cfg and Canoa and canoa",
            "agents.cfg and Agents and agents",
        ),
        (
            "Hasta que Canoa se cierre; canoa.cfg",
            "Hasta que Agents se cierre; agents.cfg",
        ),
        // A longer name that holds the words is not the product, the program or the file.
        (
            "canoa-kb and dev.boriken.canoa and ~/.canoa and /canoa/x",
            "canoa-kb and dev.boriken.canoa and ~/.canoa and /canoa/x",
        ),
        (
            "canoa_x, canoaX, Canoa-forge, MyCanoa, canoa.json",
            "canoa_x, canoaX, Canoa-forge, MyCanoa, canoa.json",
        ),
        ("the cañoa and Canoá", "the cañoa and Canoá"),
        ("", ""),
    ] {
        assert_eq!(branded(written, AGENTS), said, "{written}");
        assert_eq!(
            branded(written, WRITTEN),
            written,
            "the default brand's own names stay"
        );
    }
}

#[test]
fn a_translated_text_and_one_with_no_word_say_the_builds_names() {
    use crate::words::{WRITTEN, localize_as, localize_message_as};
    let proxy = "The id of the secret of the host's store that holds that login's password: the password itself is never in canoa.cfg, and an extension that runs the proxy names the secret it made.";
    let asks = "Asks you in the app, and keeps the value as long as you choose: once, for the session, until Canoa closes or for a time.";
    let answer = || json!({"title": asks, "description": proxy, "id": "canoa.cfg"});

    let mut said = answer();
    localize_as("providers/list", &mut said, "es", AGENTS);
    assert!(
        said["description"]
            .as_str()
            .expect("text")
            .contains("nunca está en agents.cfg,"),
        "{said}"
    );
    assert!(
        said["title"]
            .as_str()
            .expect("text")
            .contains("hasta que Agents se cierre"),
        "{said}"
    );
    assert_eq!(said["id"], "canoa.cfg", "an id is never a word");

    let mut own = answer();
    localize_as("providers/list", &mut own, "es", WRITTEN);
    assert!(
        own["description"]
            .as_str()
            .expect("text")
            .contains("nunca está en canoa.cfg,"),
        "{own}"
    );

    // A language with no table stays English, in the build's names.
    let mut english = answer();
    localize_as("providers/list", &mut english, "fr", AGENTS);
    assert_eq!(
        english["description"],
        proxy.replace("canoa.cfg", "agents.cfg")
    );
    assert_eq!(english["title"], asks.replace("Canoa", "Agents"));

    assert_eq!(
        localize_message_as("see canoa.cfg", "es", AGENTS),
        "see agents.cfg"
    );
    assert_eq!(
        localize_message_as("this host has no such method", "es", AGENTS),
        "este host no tiene ese método"
    );
}

#[test]
fn the_build_that_is_run_names_what_it_is_called() {
    use crate::words::{Names, localize, localize_as};
    let mut a = json!({"description": "Add it to canoa.cfg, Canoa."});
    let mut b = a.clone();
    localize("providers/list", &mut a, "fr");
    localize_as("providers/list", &mut b, "fr", Names::of_build());
    assert_eq!(a, b);
    let built = Names::of_build();
    assert_eq!(
        a["description"],
        format!("Add it to {}, {}.", built.config_file, built.name)
    );
}
