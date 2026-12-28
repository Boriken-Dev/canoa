//! The words of a notice: fixed phrases per event in English and Spanish, with the session's title and the agent's name where
//! the event is about a session. Nothing an agent sent but a title the session carries enters a notice: never a command, a path or
//! a tool input.

use canoa::notifier::SessionRef;

/// The longest title or name a notice carries, in characters.
const LONGEST: usize = 80;

/// What an occurrence is about, beyond its event.
#[derive(Clone, Debug, Default)]
pub(crate) struct Facts {
    /// The session, for an event about one.
    pub(crate) session: Option<SessionRef>,
    /// A figure the phrase carries (a percent, a version).
    pub(crate) figure: Option<String>,
}

/// `text` as one line of at most [`LONGEST`] characters, or `None` when nothing is left.
pub(crate) fn short_line(text: &str) -> Option<String> {
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if line.is_empty() {
        return None;
    }
    let mut chars = line.chars();
    let cut: String = chars.by_ref().take(LONGEST).collect();
    Some(if chars.next().is_some() {
        format!("{}…", cut.trim_end())
    } else {
        cut
    })
}

fn spanish(language: &str) -> bool {
    language
        .split(['-', '_'])
        .next()
        .is_some_and(|primary| primary.eq_ignore_ascii_case("es"))
}

/// The title and the body of a notice for `event`, in `language` (English for any this host has no words for).
pub(crate) fn notice(event: &str, language: &str, facts: &Facts) -> (String, String) {
    let es = spanish(language);
    let agent = facts
        .session
        .as_ref()
        .and_then(|session| session.agent.as_deref())
        .and_then(short_line)
        .unwrap_or_else(|| if es { "El agente" } else { "The agent" }.to_owned());
    let figure = facts
        .figure
        .as_deref()
        .and_then(short_line)
        .unwrap_or_default();
    let body = match (event, es) {
        ("permission", false) => format!("{agent} asks leave to use a tool"),
        ("permission", true) => format!("{agent} pide permiso para usar una herramienta"),
        ("question", false) => format!("{agent} has a question for you"),
        ("question", true) => format!("{agent} tiene una pregunta para ti"),
        ("ask", false) if figure == "1" => format!("{agent} left something for you"),
        ("ask", false) => format!("{agent} left {figure} things for you"),
        ("ask", true) if figure == "1" => format!("{agent} dejó algo para ti"),
        ("ask", true) => format!("{agent} dejó {figure} cosas para ti"),
        ("finished", false) => format!("{agent} finished its turn"),
        ("finished", true) => format!("{agent} terminó su turno"),
        ("failed", false) => format!("{agent} could not finish its turn"),
        ("failed", true) => format!("{agent} no pudo terminar su turno"),
        ("usage_warn", false) => format!("A usage limit is near {figure}")
            .trim_end()
            .to_owned(),
        ("usage_warn", true) => format!("Un límite de uso está cerca {figure}")
            .trim_end()
            .to_owned(),
        ("usage_stop", false) => "A usage limit was reached".to_owned(),
        ("usage_stop", true) => "Se alcanzó un límite de uso".to_owned(),
        ("update_failed", false) => "An update failed".to_owned(),
        ("update_failed", true) => "Una actualización falló".to_owned(),
        ("setup_changed", false) => format!("Setup needed: {figure}").trim_end().to_owned(),
        ("setup_changed", true) => format!("Hace falta configurar: {figure}")
            .trim_end()
            .to_owned(),
        ("host_restarted", false) => "The host restarted".to_owned(),
        ("host_restarted", true) => "El servidor se reinició".to_owned(),
        ("host_updated", false) => format!("The host was updated {figure}")
            .trim_end()
            .to_owned(),
        ("host_updated", true) => format!("El servidor se actualizó {figure}")
            .trim_end()
            .to_owned(),
        (_, false) => "Something happened".to_owned(),
        (_, true) => "Algo ocurrió".to_owned(),
    };
    let title = facts.session.as_ref().map_or_else(
        || "Canoa".to_owned(),
        |session| {
            session
                .title
                .as_deref()
                .and_then(short_line)
                .unwrap_or_else(|| {
                    if es {
                        "Una conversación"
                    } else {
                        "A conversation"
                    }
                    .to_owned()
                })
        },
    );
    (title, body)
}

/// The title and the body of the notice that puts one permission request to a phone: the session's title, then the agent, the tool's
/// name and the one-line title (and, only when the entry lets the approver see it, the command) the approver is shown.
pub(crate) fn approval(
    language: &str,
    session: &SessionRef,
    tool: &canoa::approver::Tool,
) -> (String, String) {
    let es = spanish(language);
    let agent = session
        .agent
        .as_deref()
        .and_then(short_line)
        .unwrap_or_else(|| if es { "El agente" } else { "The agent" }.to_owned());
    let name = short_line(&tool.name).unwrap_or_else(|| tool.kind.clone());
    let mut body = if es {
        format!("{agent} pide permiso para usar {name}")
    } else {
        format!("{agent} asks leave to use {name}")
    };
    if let Some(title) = short_line(&tool.title).filter(|title| *title != name) {
        body = format!("{body}: {title}");
    }
    if let Some(command) = tool.command.as_deref().and_then(short_line) {
        body = format!("{body} ({command})");
    }
    let title = session
        .title
        .as_deref()
        .and_then(short_line)
        .unwrap_or_else(|| {
            if es {
                "Una conversación"
            } else {
                "A conversation"
            }
            .to_owned()
        });
    (title, body)
}

/// What the two buttons of an approval say.
pub(crate) fn buttons(language: &str) -> (&'static str, &'static str) {
    if spanish(language) {
        ("Permitir", "Rechazar")
    } else {
        ("Allow", "Refuse")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session(title: Option<&str>) -> Facts {
        let mut reference = SessionRef::new("s1");
        reference.title = title.map(str::to_owned);
        reference.agent = Some("Claude".to_owned());
        Facts {
            session: Some(reference),
            figure: None,
        }
    }

    #[test]
    fn a_notice_names_the_session_and_the_agent_and_a_fixed_phrase() {
        let (title, body) = notice("permission", "en", &session(Some("Fix the build")));
        assert_eq!(title, "Fix the build");
        assert_eq!(body, "Claude asks leave to use a tool");
        let (title, body) = notice("finished", "es-PR", &session(None));
        assert_eq!(title, "Una conversación");
        assert_eq!(body, "Claude terminó su turno");
    }

    #[test]
    fn what_was_left_for_the_person_is_counted_in_both_languages() {
        let mut facts = session(Some("Fix the build"));
        for (figure, english, spanish) in [
            (
                "1",
                "Claude left something for you",
                "Claude dejó algo para ti",
            ),
            (
                "3",
                "Claude left 3 things for you",
                "Claude dejó 3 cosas para ti",
            ),
        ] {
            facts.figure = Some(figure.to_owned());
            assert_eq!(notice("ask", "en", &facts).1, english);
            assert_eq!(notice("ask", "es", &facts).1, spanish);
        }
    }

    #[test]
    fn a_title_is_one_short_line_and_a_host_event_names_no_session() {
        let long = format!("a\n\n  b {}", "x".repeat(200));
        let (title, _) = notice("failed", "en", &session(Some(&long)));
        assert!(
            !title.contains('\n') && title.chars().count() <= LONGEST + 1,
            "{title}"
        );
        let facts = Facts {
            session: None,
            figure: Some("1.2".into()),
        };
        let (title, body) = notice("host_updated", "en", &facts);
        assert_eq!(
            (title.as_str(), body.as_str()),
            ("Canoa", "The host was updated 1.2")
        );
    }
}
