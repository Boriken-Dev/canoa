//! Every word the add-in says to the person, in English and Spanish: the message boxes, the lines the pane shows while the chat is
//! not there, and the reasons it gives when it cannot show it. What the agent or a document wrote is not here: it stays as written.
//!
//! The person's language is the one the app and the host read (`[appearance] language` in the config file), else Windows' own
//! display language, else English. A text that has no Spanish form does not compile: [`Text::both`] is one `match` over every
//! text, and the tests read each one in both languages.

use std::path::Path;

use crate::brand::{CONFIG_FILE, NAME, PROGRAM};

/// A language the add-in has words for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Language {
    /// English, the language of the logs and the fall back.
    English,
    /// Spanish.
    Spanish,
}

impl Language {
    /// The language a code names (`es`, `es-MX`, `en-US`, in any case); `None` for one the add-in has no words for.
    #[must_use]
    pub fn from_code(code: &str) -> Option<Self> {
        let primary = code.trim().split(['-', '_']).next()?.to_ascii_lowercase();
        match primary.as_str() {
            "en" => Some(Self::English),
            "es" => Some(Self::Spanish),
            _ => None,
        }
    }

    /// The language the config file's `[appearance] language` names, when it names one.
    #[must_use]
    pub fn of_config(text: &str) -> Option<Self> {
        let config: Config = toml::from_str(text).ok()?;
        Self::from_code(&config.appearance?.language?)
    }

    /// The language of the person's Windows, from the locale name it keeps for them (`es-PR`, `en-US`).
    #[must_use]
    pub fn of_windows() -> Option<Self> {
        let key = windows_registry::CURRENT_USER
            .open(r"Control Panel\International")
            .ok()?;
        Self::from_code(&key.get_string("LocaleName").ok()?)
    }

    /// The person's language now: the config file's, else Windows', else English.
    #[must_use]
    pub fn current() -> Self {
        crate::host::config_file()
            .and_then(|file| read_language(&file))
            .or_else(Self::of_windows)
            .unwrap_or(Self::English)
    }
}

/// The part of the config file the language is read from; the rest is the host's.
#[derive(serde::Deserialize)]
struct Config {
    appearance: Option<Appearance>,
}

/// `[appearance]`.
#[derive(serde::Deserialize)]
struct Appearance {
    language: Option<String>,
}

fn read_language(file: &Path) -> Option<Language> {
    Language::of_config(&std::fs::read_to_string(file).ok()?)
}

/// A sentence in both languages, for what is made before anyone knows who will read it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Said {
    /// In English.
    pub en: String,
    /// In Spanish.
    pub es: String,
}

impl Said {
    /// A sentence in both languages.
    #[must_use]
    pub fn new(en: impl Into<String>, es: impl Into<String>) -> Self {
        Self {
            en: en.into(),
            es: es.into(),
        }
    }

    /// Nothing to say (a call that asks no question).
    #[must_use]
    pub fn none() -> Self {
        Self::default()
    }

    /// The sentence in `language`.
    #[must_use]
    pub fn in_(&self, language: Language) -> &str {
        match language {
            Language::English => &self.en,
            Language::Spanish => &self.es,
        }
    }
}

/// Something the add-in says to the person.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Text {
    /// A click could not make the pane.
    PaneFailed {
        /// The error code Office or Windows gave.
        error: i32,
    },
    /// The question a change or a send puts to the person.
    Asks {
        /// The agent that asks.
        agent: String,
        /// Where it runs.
        whence: Said,
        /// The tool.
        tool: String,
        /// What it would do.
        summary: Said,
        /// Whether it sends something to other people.
        send: bool,
    },
    /// The pane is looking for the host.
    Looking,
    /// The thread that looks for the host could not be made.
    CouldNotLook {
        /// What the system said.
        why: String,
    },
    /// The address the host gave cannot be used.
    AddressUnusable,
    /// The browser is being made.
    OpeningChat,
    /// The browser could not show the chat.
    ChatFailed {
        /// Why.
        why: String,
    },
    /// No home folder could be worked out.
    NoHome,
    /// No host runs and the add-in cannot start one.
    NotRunning,
    /// A host was started and did not open its door.
    NotStarted {
        /// Why.
        why: String,
    },
    /// The host serves no web app.
    NoWebApp,
    /// The web app is served without the Office pages.
    WebAppNotForOffice,
    /// The host named an address that is not on this computer.
    NotLocal {
        /// The address.
        url: String,
    },
    /// The host answered something that is not a host's answer.
    Unreadable {
        /// What was wrong.
        why: String,
    },
}

impl Text {
    /// How many kinds of text there are, which a test holds [`Text::samples`] to.
    pub const KINDS: usize = 14;

    /// This text's place among the kinds. Written as a `match` with no fall back, so a new kind must be given a number here.
    #[must_use]
    pub const fn kind(&self) -> usize {
        match self {
            Self::PaneFailed { .. } => 0,
            Self::Asks { .. } => 1,
            Self::Looking => 2,
            Self::CouldNotLook { .. } => 3,
            Self::AddressUnusable => 4,
            Self::OpeningChat => 5,
            Self::ChatFailed { .. } => 6,
            Self::NoHome => 7,
            Self::NotRunning => 8,
            Self::NotStarted { .. } => 9,
            Self::NoWebApp => 10,
            Self::WebAppNotForOffice => 11,
            Self::NotLocal { .. } => 12,
            Self::Unreadable { .. } => 13,
        }
    }

    /// The text in English and in Spanish. A `match` with no fall back: a text with one language does not compile.
    #[must_use]
    pub fn both(&self) -> Said {
        match self {
            Self::PaneFailed { error } => Said::new(
                format!(
                    "{NAME} could not open its pane (error {error:#010x}). The add-in's log says more."
                ),
                format!(
                    "{NAME} no pudo abrir su panel (error {error:#010x}). El registro del complemento dice más."
                ),
            ),
            Self::Asks {
                agent,
                whence,
                tool,
                summary,
                send,
            } => {
                let frame = |said: &str,
                             whence: &str,
                             uses: &str,
                             sends: &str,
                             changes: &str,
                             allow: &str| {
                    format!(
                        "{agent} ({whence}) {uses} {tool}:\n\n{said}\n\n{}\n\n{allow}",
                        if *send { sends } else { changes }
                    )
                };
                Said::new(
                    frame(
                        &summary.en,
                        &whence.en,
                        "asks to use",
                        "This SENDS a message to other people.",
                        "It changes what is open here.",
                        "Allow it?",
                    ),
                    frame(
                        &summary.es,
                        &whence.es,
                        "pide usar",
                        "Esto ENVÍA un mensaje a otras personas.",
                        "Cambia lo que está abierto aquí.",
                        "¿Lo permite?",
                    ),
                )
            }
            Self::Looking => Said::new(format!("Looking for {NAME}…"), format!("Buscando {NAME}…")),
            Self::CouldNotLook { why } => Said::new(
                format!("{NAME} could not look for its host ({why})."),
                format!("{NAME} no pudo buscar su servidor ({why})."),
            ),
            Self::AddressUnusable => Said::new(
                format!("{NAME}'s web address is not usable."),
                format!("La dirección web de {NAME} no se puede usar."),
            ),
            Self::OpeningChat => Said::new("Opening the chat…", "Abriendo el chat…"),
            Self::ChatFailed { why } => Said::new(
                format!("The chat could not be shown: {why}."),
                format!("No se pudo mostrar el chat: {why}."),
            ),
            Self::NoHome => Said::new(
                format!("{NAME}'s home folder could not be worked out for this user."),
                format!("No se pudo determinar la carpeta de {NAME} para este usuario."),
            ),
            Self::NotRunning => Said::new(
                format!(
                    "{NAME} is not running, and the add-in does not know how to start it. Start {NAME}, or run `{PROGRAM} native install` once."
                ),
                format!(
                    "{NAME} no está en marcha y el complemento no sabe iniciarlo. Inicie {NAME}, o ejecute `{PROGRAM} native install` una vez."
                ),
            ),
            Self::NotStarted { why } => Said::new(
                format!("{NAME} could not be started: {why}"),
                format!("No se pudo iniciar {NAME}: {why}"),
            ),
            Self::NoWebApp => Said::new(
                format!(
                    "{NAME} is running but does not serve its web app. Add a [host.web] table with office = true and office_local = true to {CONFIG_FILE}."
                ),
                format!(
                    "{NAME} está en marcha pero no sirve su aplicación web. Añada una tabla [host.web] con office = true y office_local = true a {CONFIG_FILE}."
                ),
            ),
            Self::WebAppNotForOffice => Said::new(
                format!(
                    "{NAME}'s web app is served without the Office pages. Set office = true and office_local = true in [host.web] of {CONFIG_FILE}."
                ),
                format!(
                    "La aplicación web de {NAME} se sirve sin las páginas de Office. Ponga office = true y office_local = true en [host.web] de {CONFIG_FILE}."
                ),
            ),
            Self::NotLocal { url } => Said::new(
                format!(
                    "{NAME}'s door named a web address that is not on this computer ({url}), so it was not opened."
                ),
                format!(
                    "La puerta de {NAME} indicó una dirección web que no es de este equipo ({url}), así que no se abrió."
                ),
            ),
            Self::Unreadable { why } => Said::new(
                format!("{NAME}'s door answered something unexpected: {why}"),
                format!("La puerta de {NAME} respondió algo inesperado: {why}"),
            ),
        }
    }

    /// The text in `language`.
    #[must_use]
    pub fn say(&self, language: Language) -> String {
        self.both().in_(language).to_owned()
    }

    /// One of every kind, with every part filled, for the tests.
    #[must_use]
    pub fn samples() -> Vec<Self> {
        let why = || "a reason".to_owned();
        vec![
            Self::PaneFailed { error: 5 },
            Self::Asks {
                agent: "Agent".to_owned(),
                whence: Said::new("here", "aquí"),
                tool: "word_insert_text".to_owned(),
                summary: Said::new("Do it", "Hágalo"),
                send: false,
            },
            Self::Asks {
                agent: "Agent".to_owned(),
                whence: Said::new("here", "aquí"),
                tool: "outlook_send_draft".to_owned(),
                summary: Said::new("Send it", "Envíelo"),
                send: true,
            },
            Self::Looking,
            Self::CouldNotLook { why: why() },
            Self::AddressUnusable,
            Self::OpeningChat,
            Self::ChatFailed { why: why() },
            Self::NoHome,
            Self::NotRunning,
            Self::NotStarted { why: why() },
            Self::NoWebApp,
            Self::WebAppNotForOffice,
            Self::NotLocal {
                url: "http://example.test".to_owned(),
            },
            Self::Unreadable { why: why() },
        ]
    }
}
