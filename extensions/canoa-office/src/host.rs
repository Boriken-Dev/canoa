//! Finding the person's Canoa host with no address written anywhere, and starting one when none answers.
//!
//! The host that holds a home opens a door in it: a named pipe whose name is made from the home's path, which the browser
//! extension's native host also uses. Its `@hello` says, among other things, where the host's web app is. The home is the one
//! `canoa` itself uses (`AGENTIC_PEER_HOME`, else the brand's home folder in the user's folder). With no host running, the program the
//! config file recorded for starting one (`[host.native]` `program` and `args`) is started detached, so that sessions outlive Office.

use std::fs::{File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use guatiao::{List, Map, TryAsRef, Value as GuatiaoValue};
use serde_json::{Value, json};
use sha2::{Digest as _, Sha256};

/// The environment variable that names a home other than the user's own.
pub const HOME_ENV: &str = "AGENTIC_PEER_HOME";
/// The variable that names the canoa.cfg files, as `canoa` reads it.
pub const CONFIG_ENV: &str = "CANOA_CONFIG";

/// The most a door's answer may weigh.
const MAX_HELLO: usize = 64 * 1024;

/// `ERROR_PIPE_BUSY`: every instance of the pipe is serving someone; it is free again in a moment.
const PIPE_BUSY: i32 = 231;

/// The door entry the add-in offers its tools through.
pub const TOOLS_ENTRY: &str = "@office-tools";

/// How long the add-in waits for a host it started to open its door.
pub const START_WAIT: Duration = Duration::from_secs(25);

/// Where the host's web app is, as its door says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Web {
    /// The address, on this computer.
    pub url: String,
    /// Whether the host serves the add-in's chat-only app.
    pub office: bool,
    /// Whether it accepts the key of the page it serves from this computer, which is how the pane is let in with nothing typed.
    pub office_local: bool,
}

/// The host as the add-in needs it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Located {
    /// The web app.
    pub web: Web,
    /// The home's secret, when the host asks the page to carry it (`office_secret`).
    pub secret: Option<String>,
}

/// Why no chat could be shown, in words for the person.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failure {
    /// No home directory can be worked out for this user.
    NoHome,
    /// No host holds the home and the home does not say how to start one.
    NotRunning,
    /// A host was started and did not open its door in time, or could not be started.
    NotStarted(String),
    /// The host runs but its door does not say where a web app is.
    NoWebApp,
    /// The web app is there but not for the add-in: `office` or `office_local` is off.
    WebAppNotForOffice,
    /// The door named an address that is not on this computer, which the add-in does not open.
    NotLocal(String),
    /// The door answered something that is not a host's answer.
    Unreadable(String),
}

impl Failure {
    /// The reason as a text in both languages.
    #[must_use]
    pub fn text(&self) -> crate::text::Text {
        use crate::text::Text;
        match self {
            Self::NoHome => Text::NoHome,
            Self::NotRunning => Text::NotRunning,
            Self::NotStarted(why) => Text::NotStarted { why: why.clone() },
            Self::NoWebApp => Text::NoWebApp,
            Self::WebAppNotForOffice => Text::WebAppNotForOffice,
            Self::NotLocal(url) => Text::NotLocal { url: url.clone() },
            Self::Unreadable(why) => Text::Unreadable { why: why.clone() },
        }
    }
}

/// English, which is what the log and the tests read; the pane says it in the person's language (`Failure::text`).
impl core::fmt::Display for Failure {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(&self.text().say(crate::text::Language::English))
    }
}

/// The home `canoa` uses for this user.
#[must_use]
pub fn home_dir() -> Option<PathBuf> {
    home_dir_from(
        std::env::var_os(HOME_ENV)
            .filter(|value| !value.is_empty())
            .map(PathBuf::from),
        std::env::home_dir(),
    )
}

/// The home from the variable's value and the user's folder: the variable, else the brand's home folder in the user's folder.
#[must_use]
pub fn home_dir_from(variable: Option<PathBuf>, user: Option<PathBuf>) -> Option<PathBuf> {
    variable.or_else(|| user.map(|dir| dir.join(crate::brand::HOME_DIR)))
}

/// The name of the door of the host that holds `home`: the program's name, `-native-` and 16 hexadecimal digits of SHA-256 over the home's
/// path, in lower case (the one `canoa_host::native::door_name` makes).
#[must_use]
pub fn door_name(home: &Path) -> String {
    let path = std::fs::canonicalize(home)
        .or_else(|_| std::path::absolute(home))
        .unwrap_or_else(|_| home.to_owned());
    let text = path.to_string_lossy().to_lowercase();
    let digest = Sha256::digest(text.as_bytes());
    let mut hex = String::new();
    for byte in digest.iter().take(8) {
        hex.push_str(&format!("{byte:02x}"));
    }
    format!("{}-native-{hex}", crate::brand::PROGRAM)
}

/// The file-system path of a pipe.
#[must_use]
pub fn pipe_path(name: &str) -> String {
    format!(r"\\.\pipe\{name}")
}

pub(crate) fn write_frame(pipe: &mut impl Write, body: &[u8]) -> io::Result<()> {
    let length = u32::try_from(body.len()).map_err(io::Error::other)?;
    let mut frame = length.to_le_bytes().to_vec();
    frame.extend_from_slice(body);
    pipe.write_all(&frame)
}

pub(crate) fn read_frame(pipe: &mut impl Read, most: usize) -> io::Result<Vec<u8>> {
    let mut length = [0_u8; 4];
    pipe.read_exact(&mut length)?;
    let length = usize::try_from(u32::from_le_bytes(length)).unwrap_or(usize::MAX);
    if length == 0 || length > most {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "a door answers with a message of a size no door sends",
        ));
    }
    let mut body = vec![0; length];
    pipe.read_exact(&mut body)?;
    Ok(body)
}

/// Opens the door `pipe` (a path from [`pipe_path`]) and says in its first message which entry is wanted. The door's own answer is
/// still to be read. A door whose server runs as another user is refused.
///
/// # Errors
///
/// `NotFound` for no pipe of that name; any other error says why the door cannot be spoken to.
pub(crate) fn knock(pipe: &str, open: &str) -> io::Result<File> {
    let mut attempts = 0;
    let mut stream = loop {
        match OpenOptions::new().read(true).write(true).open(pipe) {
            Ok(stream) => break stream,
            Err(error) if error.raw_os_error() == Some(PIPE_BUSY) && attempts < 20 => {
                attempts += 1;
                std::thread::sleep(Duration::from_millis(50));
            }
            Err(error) => return Err(error),
        }
    };
    // The door is spoken to only by this user's own program, and it is believed only if it is.
    match crate::owner::server_is_this_user(&stream) {
        Ok(true) => {}
        Ok(false) => {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "another user's program holds the door",
            ));
        }
        Err(error) => {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                format!("the door's holder could not be checked ({error})"),
            ));
        }
    }
    let ask = json!({ "canoa_native": 1, "open": open, "origin": "" });
    write_frame(&mut stream, ask.to_string().as_bytes())?;
    Ok(stream)
}

/// The door's `@hello` answer, or the error that says no door answers: `NotFound` for no pipe of that name.
///
/// # Errors
///
/// When the pipe cannot be opened or does not speak the door's framing.
pub fn hello(pipe: &str) -> io::Result<Value> {
    // The door's answer names the address the pane opens: it is believed only from this user's own program.
    let mut stream = knock(pipe, "@hello")?;
    let body = read_frame(&mut stream, MAX_HELLO)?;
    serde_json::from_slice(&body).map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))
}

/// Whether `url` names this computer by a loopback name or address, over HTTP or HTTPS.
#[must_use]
pub fn is_local(url: &str) -> bool {
    let Ok(parsed) = url::Url::parse(url) else {
        return false;
    };
    matches!(parsed.scheme(), "http" | "https")
        && match parsed.host() {
            Some(url::Host::Domain(name)) => name.eq_ignore_ascii_case("localhost"),
            Some(url::Host::Ipv4(address)) => address.is_loopback(),
            Some(url::Host::Ipv6(address)) => address.is_loopback(),
            None => false,
        }
}

/// What the door's `hello` says of the web app.
///
/// # Errors
///
/// [`Failure::NoWebApp`] with no `web` in it, [`Failure::WebAppNotForOffice`] when the add-in's pages or its admission are off,
/// [`Failure::NotLocal`] for an address that is not on this computer, [`Failure::Unreadable`] for anything else.
pub fn web_of(hello: &Value) -> Result<Web, Failure> {
    let Some(web) = hello.get("web_app") else {
        return Err(Failure::NoWebApp);
    };
    let url = web
        .get("url")
        .and_then(Value::as_str)
        .ok_or_else(|| Failure::Unreadable("the web address is not text".to_owned()))?;
    let web = Web {
        url: url.to_owned(),
        office: web.get("office").and_then(Value::as_bool).unwrap_or(false),
        office_local: web
            .get("office_local")
            .and_then(Value::as_bool)
            .unwrap_or(false),
    };
    if !is_local(&web.url) {
        return Err(Failure::NotLocal(web.url));
    }
    if !(web.office && web.office_local) {
        return Err(Failure::WebAppNotForOffice);
    }
    Ok(web)
}

/// The home's secret, when the host made one: `<home>/office/secret`.
#[must_use]
pub fn secret(home: &Path) -> Option<String> {
    let text = std::fs::read_to_string(home.join("office").join("secret")).ok()?;
    let text = text.trim();
    (!text.is_empty()).then(|| text.to_owned())
}

/// canoa.cfg's bytes as a table of settings, in the format the first line names; `None` for a document that is not one.
pub(crate) fn read_config(bytes: &[u8]) -> Option<GuatiaoValue> {
    static FORMATS: OnceLock<anycfg::Formats<GuatiaoValue>> = OnceLock::new();
    let formats = FORMATS.get_or_init(|| {
        let mut formats = anycfg::Formats::new();
        let registered =
            guatiao_serde::anycfg::register(&mut formats, guatiao_serde::Presentation::new())
                .and_then(|()| formats.register_auto(["cfg"], "toml"));
        if registered.is_err() {
            return anycfg::Formats::new();
        }
        formats
    });
    let document = formats
        .from_slice(
            bytes,
            anycfg::Options::new().name(crate::brand::CONFIG_FILE),
        )
        .ok()?;
    TryAsRef::<Map>::try_as_ref(&document)
        .is_some()
        .then_some(document)
}

/// The value at `path` below `document`, through tables.
pub(crate) fn setting<'a>(document: &'a GuatiaoValue, path: &[&str]) -> Option<&'a GuatiaoValue> {
    path.iter().try_fold(document, |here, key| {
        TryAsRef::<Map>::try_as_ref(here)?.get(key)
    })
}

/// A value that is text.
pub(crate) fn text_of(value: &GuatiaoValue) -> Option<&str> {
    TryAsRef::<str>::try_as_ref(value)
}

/// What starting a host runs: `[host.native]` `program` and `args` of canoa.cfg, which `canoa native install` writes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Launch {
    /// The program.
    pub program: PathBuf,
    /// Its arguments.
    pub args: Vec<String>,
}

impl Launch {
    /// The launch recorded in the canoa.cfg at `config`, in whichever format its first line names (TOML when it names none), or
    /// `None` when there is none, the file cannot be read, or it records no program.
    #[must_use]
    pub fn read(config: &Path) -> Option<Self> {
        let document = read_config(&std::fs::read(config).ok()?)?;
        let native = setting(&document, &["host", "native"])?;
        let program = PathBuf::from(text_of(setting(native, &["program"])?)?);
        let args = setting(native, &["args"])
            .and_then(TryAsRef::<List>::try_as_ref)
            .map(|args| args.iter().filter_map(text_of).map(str::to_owned).collect())
            .unwrap_or_default();
        Some(Self { program, args })
    }

    /// Starts the program, detached from this process and from the job Office may have put it in, so it outlives both.
    ///
    /// # Errors
    ///
    /// When the program cannot be started.
    pub fn start(&self) -> io::Result<u32> {
        use std::os::windows::process::CommandExt as _;
        const DETACHED_PROCESS: u32 = 0x0000_0008;
        const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
        const CREATE_BREAKAWAY_FROM_JOB: u32 = 0x0100_0000;
        let run = |flags: u32| {
            Command::new(&self.program)
                .args(&self.args)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .creation_flags(flags)
                .spawn()
        };
        match run(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP | CREATE_BREAKAWAY_FROM_JOB) {
            Ok(child) => Ok(child.id()),
            // A job that forbids leaving it: the process still starts, in the job.
            Err(error) if error.kind() == io::ErrorKind::PermissionDenied => {
                run(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP).map(|child| child.id())
            }
            Err(error) => Err(error),
        }
    }
}

/// The person's own configuration file: the last file `CANOA_CONFIG` lists, else the brand's folder and file (`Canoa\canoa.cfg`) in the
/// roaming application data folder.
#[must_use]
pub fn config_file() -> Option<PathBuf> {
    config_file_from(
        std::env::var_os(CONFIG_ENV).filter(|value| !value.is_empty()),
        std::env::var_os("APPDATA").map(PathBuf::from),
    )
}

/// [`config_file`] from the variable's value and the application data folder.
#[must_use]
pub fn config_file_from(
    variable: Option<std::ffi::OsString>,
    appdata: Option<PathBuf>,
) -> Option<PathBuf> {
    match variable {
        Some(listed) => {
            let files: Vec<PathBuf> = std::env::split_paths(&listed)
                .filter(|path| !path.as_os_str().is_empty())
                .collect();
            files.last().map(|path| {
                let text = path.to_string_lossy();
                PathBuf::from(text.strip_prefix('+').unwrap_or(&text))
            })
        }
        None => appdata.map(|dir| {
            dir.join(crate::brand::FOLDER)
                .join(crate::brand::CONFIG_FILE)
        }),
    }
}

/// Finds the host of `home`, starting one with `starter` when no door answers and waiting up to `wait` for it to open its door.
///
/// # Errors
///
/// A [`Failure`] saying why there is no web app to show.
pub fn locate_with(
    home: &Path,
    config: &Path,
    wait: Duration,
    starter: &dyn Fn(&Launch) -> io::Result<u32>,
) -> Result<Located, Failure> {
    let pipe = pipe_path(&door_name(home));
    let answer = match hello(&pipe) {
        Ok(answer) => answer,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            let launch = Launch::read(config).ok_or(Failure::NotRunning)?;
            starter(&launch).map_err(|error| Failure::NotStarted(error.to_string()))?;
            let until = Instant::now() + wait;
            loop {
                std::thread::sleep(Duration::from_millis(250));
                match hello(&pipe) {
                    Ok(answer) => break answer,
                    Err(error)
                        if error.kind() == io::ErrorKind::NotFound && Instant::now() < until => {}
                    Err(error) => {
                        return Err(Failure::NotStarted(format!(
                            "it did not open its door in time ({error})"
                        )));
                    }
                }
            }
        }
        Err(error) => return Err(Failure::Unreadable(error.to_string())),
    };
    Ok(Located {
        web: web_of(&answer)?,
        secret: secret(home),
    })
}

/// Asks the door of the host that holds `home` where it is now, and starts nothing: a pane that already shows the chat uses it to
/// see that the host went to another address.
///
/// # Errors
///
/// [`Failure::NotRunning`] when no host holds the home, else a [`Failure`] saying why there is no web app to show.
pub fn find_with(home: &Path) -> Result<Located, Failure> {
    match hello(&pipe_path(&door_name(home))) {
        Ok(answer) => Ok(Located {
            web: web_of(&answer)?,
            secret: secret(home),
        }),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Err(Failure::NotRunning),
        Err(error) => Err(Failure::Unreadable(error.to_string())),
    }
}

/// [`find_with`] for the person's own home.
///
/// # Errors
///
/// A [`Failure`] saying why there is no web app to show.
pub fn find() -> Result<Located, Failure> {
    find_with(&home_dir().ok_or(Failure::NoHome)?)
}

/// [`locate_with`] for the person's own home, starting the recorded program.
///
/// # Errors
///
/// A [`Failure`] saying why there is no web app to show.
pub fn locate() -> Result<Located, Failure> {
    let home = home_dir().ok_or(Failure::NoHome)?;
    let config = config_file().ok_or(Failure::NoHome)?;
    locate_with(&home, &config, START_WAIT, &Launch::start)
}
