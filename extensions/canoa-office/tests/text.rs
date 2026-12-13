//! What the add-in says to the person: every text has Spanish words, the language is the one the app and host are set to, and the
//! English a log reads is unchanged.

#![cfg(windows)]

use std::collections::BTreeSet;

use canoa_office::ask::words;
use canoa_office::host::Failure;
use canoa_office::text::{Language, Said, Text};
use canoa_office::tools::serve::Question;

#[test]
fn every_text_has_spanish_words_that_are_not_the_english_ones() {
    let samples = Text::samples();
    let kinds: BTreeSet<usize> = samples.iter().map(Text::kind).collect();
    assert_eq!(
        kinds,
        (0..Text::KINDS).collect(),
        "a sample of every kind of text, so that none escapes the check below"
    );
    for text in &samples {
        let both = text.both();
        assert!(!both.en.is_empty() && !both.es.is_empty(), "{text:?}");
        assert_ne!(both.en, both.es, "{text:?} has no Spanish of its own");
        assert_eq!(text.say(Language::English), both.en);
        assert_eq!(text.say(Language::Spanish), both.es);
        // What was filled in is carried into both.
        for piece in ["a reason", "http://example.test", "Agent"] {
            assert_eq!(
                both.en.contains(piece),
                both.es.contains(piece),
                "{piece} in {text:?}"
            );
        }
    }
}

#[test]
fn every_failure_is_said_in_spanish_and_displays_in_english() {
    for failure in [
        Failure::NoHome,
        Failure::NotRunning,
        Failure::NotStarted("why".to_owned()),
        Failure::NoWebApp,
        Failure::WebAppNotForOffice,
        Failure::NotLocal("http://example.test".to_owned()),
        Failure::Unreadable("why".to_owned()),
    ] {
        let both = failure.text().both();
        assert_ne!(both.en, both.es, "{failure:?}");
        assert_eq!(failure.to_string(), both.en, "the log stays English");
    }
}

#[test]
fn the_box_a_write_puts_to_the_person_is_in_their_language() {
    let question = Question {
        agent: "Claude".to_owned(),
        whence: "this computer".to_owned(),
        whence_es: "este equipo".to_owned(),
        tool: "outlook_send_draft".to_owned(),
        summary: "SEND the message to Bea".to_owned(),
        summary_es: "ENVIAR el mensaje a Bea".to_owned(),
        send: true,
    };
    let english = words(&question, Language::English);
    assert!(
        english.contains("asks to use outlook_send_draft"),
        "{english}"
    );
    assert!(
        english.contains("SEND the message to Bea") && english.contains("SENDS"),
        "{english}"
    );
    assert!(english.ends_with("Allow it?"), "{english}");
    let spanish = words(&question, Language::Spanish);
    assert!(
        spanish.contains("pide usar outlook_send_draft"),
        "{spanish}"
    );
    assert!(
        spanish.contains("ENVIAR el mensaje a Bea") && spanish.contains("ENVÍA"),
        "{spanish}"
    );
    assert!(spanish.ends_with("¿Lo permite?"), "{spanish}");
    assert!(!spanish.contains("Allow it"), "{spanish}");
    assert!(
        spanish.contains("(este equipo)") && !spanish.contains("this computer"),
        "{spanish}"
    );
}

#[test]
fn the_language_is_the_configs_then_windows_and_a_region_does_not_matter() {
    assert_eq!(Language::from_code("es"), Some(Language::Spanish));
    assert_eq!(Language::from_code("es-PR"), Some(Language::Spanish));
    assert_eq!(Language::from_code("ES_mx"), Some(Language::Spanish));
    assert_eq!(Language::from_code("en-US"), Some(Language::English));
    assert_eq!(Language::from_code("fr"), None);
    assert_eq!(Language::from_code(""), None);
    assert_eq!(
        Language::of_config("[appearance]\nlanguage = \"es\"\n"),
        Some(Language::Spanish)
    );
    assert_eq!(
        Language::of_config("[appearance]\nzoom = 1.0\n[host]\n"),
        None,
        "no language chosen: the system's is used"
    );
    assert_eq!(Language::of_config("not toml ["), None);
    assert_eq!(Said::new("a", "b").in_(Language::Spanish), "b");
}
