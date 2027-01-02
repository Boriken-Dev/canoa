//! The browser extension's way to this host: a native messaging host (`dev.boriken.canoa`) that is a relay, not a host. The
//! browser starts the program once per connection; it moves bytes between the browser and the door of the host that holds the
//! home, and starts that host when asked. Proof, pairing and scope happen end to end between the extension and the host, so
//! the relay sees sealed records and can say nothing for either side.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "a relay names what it uses from std"
)]

use std::fs;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use agentic_peer::Error;
use agentic_peer::companion::{self, Browser, Registration};
use cabuya::auth::{Identity, Method};
use coqui_transport_pipe::{OsIdentity, ReadTimeout as _};
use coqui_transport_web::frame;
use data_encoding::BASE64;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest as _, Sha256};

use canoa::config_store::{Changes, ConfigStore as _, Key, Op, json_of, value_of};
use coqui_db::Value as Cell;

use crate::config::Layers;
use crate::config_store::FileStore;
use crate::control::discover;
use crate::home::{Home, LockError};
use crate::host_db::{DoorOrigin, HostDb};
use crate::pipe::{self, PipeName, Stream};

/// The name the extension passes to `connectNative`.
pub const HOST_NAME: &str = canoa::brand::ID;
/// The ids of the extension builds that may start the native host without being named at install, from `manifest.json`'s `key`
/// (an unpacked build) and, once published, the stores' ids.
pub const KNOWN_EXTENSIONS: &[&str] = &["lpppofcphpjkedfnpbpabhmiamaicaed"];
/// What a door connection's first message may weigh, and the most a reply to it may.
pub const MAX_PREAMBLE: usize = 64 * 1024;
/// The most one piece of a link's bytes carries, in either direction. Base64 of it and the message around it stay under the
/// 1 MiB the browser takes from a native host.
pub const MAX_PIECE: usize = 768_000;
/// What `@hello` is opened as.
pub const HELLO: &str = "@hello";
/// What a program opens to offer its tools to the host's sessions.
pub const TOOLS: &str = "@tools";
/// What the Office add-in opens, on this computer, to offer the open application's tools (`outlook`, `word`, `excel`,
/// `powerpoint`) to the host's sessions. No proof is made on it: the door is this user's own, and the host takes it only with
/// `[host.web] office_local` on, the setting that already lets this user's own programs act for the Office pane.
pub const OFFICE_TOOLS: &str = "@office-tools";
/// What a program of this user opens to reach a browser's tools, with the name the browser's extension registered after it
/// (`@browser:edge`). No proof is made on it: the door is this user's own. What such a program may do is the extension's to say.
pub const BROWSER: &str = "@browser:";
/// What the pairing door is opened as.
pub const PAIR: &str = "@pair";
/// How long a relay waits for the door to answer.
const DOOR_WAIT: Duration = Duration::from_secs(5);
/// The version of the preamble.
const PREAMBLE_VERSION: u64 = 1;

/// What a door connection says first.
#[derive(Debug, PartialEq, Eq)]
pub struct Preamble {
    /// An entry's name, `@control` or `@hello`.
    pub open: String,
    /// The origin the browser reported to the relay, or empty.
    pub origin: String,
}

/// The preamble in a door connection's first message, or `None` for anything else.
#[must_use]
pub fn read_preamble(bytes: &[u8]) -> Option<Preamble> {
    let value: Value = serde_json::from_slice(bytes).ok()?;
    if value.get("canoa_native")?.as_u64()? != PREAMBLE_VERSION {
        return None;
    }
    let open = value.get("open")?.as_str()?.to_owned();
    let origin = value
        .get("origin")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .chars()
        .filter(|c| !c.is_control())
        .take(256)
        .collect();
    (!open.is_empty() && open.len() <= 256).then_some(Preamble { open, origin })
}

/// The key the browser extension pins and is answered with over this computer's pipes. It proves and pairs by Noise alone, so
/// a home that records `webcrypto` uses its Noise key here; `own`, the key in force, is that key when it is a Noise one.
pub(crate) fn door_identity(home: &Path, own: &Identity) -> Result<Identity, cabuya::Error> {
    if own.method() == Method::Noise {
        return Ok(own.clone());
    }
    Home::at(home).noise_identity()
}

/// The door of the host that holds `home`: on Windows a pipe named for the home's path, on Unix `native.sock` in the home, or
/// in the runtime directory when the path is too long for a socket.
///
/// # Errors
/// When the system has no place for a socket.
pub fn door_name(home: &Path) -> Result<PipeName, pipe::Error> {
    name_in(home, "native", "")
}

/// The pipe `canoa pair --native` waits on while the person has asked to pair a browser: beside the door, never the door itself,
/// so a host that is not running can still be paired with and the host never holds a PIN.
///
/// # Errors
/// When the system has no place for a socket.
pub fn pair_door_name(home: &Path) -> Result<PipeName, pipe::Error> {
    name_in(home, "native-pair", "-pair")
}

pub(crate) fn name_in(home: &Path, file: &str, suffix: &str) -> Result<PipeName, pipe::Error> {
    let path = fs::canonicalize(home)
        .or_else(|_| std::path::absolute(home))
        .unwrap_or_else(|_| home.to_owned());
    let mut text = path.to_string_lossy().into_owned();
    if cfg!(windows) {
        text = text.to_lowercase();
    }
    let digest = Sha256::digest(text.as_bytes());
    let hex = data_encoding::HEXLOWER.encode(&digest[..8]);
    let named = format!("{}-native-{hex}{suffix}", canoa::brand::PROGRAM);
    if cfg!(windows) {
        return PipeName::named(&named);
    }
    PipeName::at(path.join(format!("{file}.sock"))).or_else(|_| PipeName::named(&named))
}

fn read_frame(stream: &Stream, limit: usize) -> io::Result<Option<Vec<u8>>> {
    let mut reader = stream;
    let mut length = [0_u8; 4];
    match reader.read_exact(&mut length) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::UnexpectedEof => return Ok(None),
        Err(error) => return Err(error),
    }
    let length = usize::try_from(u32::from_le_bytes(length)).unwrap_or(usize::MAX);
    if length == 0 || length > limit {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "the door sent a message no door sends",
        ));
    }
    let mut body = vec![0; length];
    reader.read_exact(&mut body)?;
    Ok(Some(body))
}

/// Connects to the door and says what to open. `Ok(None)` when no host listens.
fn knock(home: &Path, origin: &str, open: &str) -> io::Result<Option<Stream>> {
    let name = if open == PAIR {
        pair_door_name(home)
    } else {
        door_name(home)
    }
    .map_err(|error| io::Error::other(error.to_string()))?;
    let stream = match Stream::connect(&name) {
        Ok(stream) => stream,
        Err(pipe::Error::NotListening) => return Ok(None),
        Err(error) => return Err(io::Error::other(error.to_string())),
    };
    // Whatever listens on the name, it is the user's own process or it is told nothing: the system says who owns the pipe's server
    // end (its owner on Windows, the peer's credentials on Unix), and a system that will not say is not trusted.
    let owner = stream.peer().and_then(|identity| same_user(&identity));
    if !owner.is_ok_and(|same| same) {
        return Err(io::Error::other("the door is not held by this user"));
    }
    let preamble = json!({ "canoa_native": PREAMBLE_VERSION, "open": open, "origin": origin });
    let framed = frame::encode(preamble.to_string().as_bytes(), MAX_PREAMBLE)
        .map_err(|error| io::Error::other(error.to_string()))?;
    (&stream).write_all(&framed)?;
    stream.set_read_timeout(Some(DOOR_WAIT))?;
    Ok(Some(stream))
}

/// Why the door did not open an entry.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Shut {
    /// Nothing listens at the door.
    NotRunning,
    /// The door could not be reached or said no, with why.
    Refused(String),
}

/// What the door answers a request with: that it is open, or why not.
#[derive(Default, Deserialize)]
#[serde(default)]
struct DoorAnswer {
    opened: bool,
    error: Option<String>,
}

/// Asks the door of the host that holds `home` for `entry`; the stream is the link, past the door's answer.
pub(crate) fn open_entry(home: &Path, origin: &str, entry: &str) -> Result<Stream, Shut> {
    let stream = match knock(home, origin, entry) {
        Ok(Some(stream)) => stream,
        Ok(None) => return Err(Shut::NotRunning),
        Err(error) => {
            return Err(Shut::Refused(format!(
                "the door could not be reached: {error}"
            )));
        }
    };
    let answer: DoorAnswer = read_frame(&stream, MAX_PREAMBLE)
        .ok()
        .flatten()
        .and_then(|bytes| serde_json::from_slice::<DoorAnswer>(&bytes).ok())
        .unwrap_or_default();
    if let Some(error) = answer.error {
        return Err(Shut::Refused(error.chars().take(200).collect()));
    }
    if !answer.opened {
        return Err(Shut::Refused("the door gave no answer".to_owned()));
    }
    stream
        .set_read_timeout(None)
        .map_err(|error| Shut::Refused(error.to_string()))?;
    Ok(stream)
}

/// The pairing door's side of its first message: the origin the browser reported, once the connection has asked for `@pair`.
/// The answer that it is open is sent here.
pub fn accept_pairing(channel: &pipe::PipeChannel) -> Option<String> {
    use coqui_transport::Channel as _;
    let first = channel.receive(Some(DOOR_WAIT)).ok().flatten()?;
    let wanted = read_preamble(&first).filter(|wanted| wanted.open == PAIR)?;
    channel.send(br#"{"opened":true}"#).ok()?;
    channel.set_max_message(cabuya::auth::MAX_PROOF_MESSAGE);
    Some(wanted.origin)
}

/// Records why the door could not be opened, or that it is open, in the host's state database: what `hello` and `status` say when
/// a browser finds the host running with no door. The row is the one place that says it, so a host that starts again and finds its
/// door open takes the old reason away.
pub(crate) fn note_door(db: &crate::host_db::HostDb, error: Option<&str>) {
    let row = crate::host_db::DoorStatus {
        error: error.map(str::to_owned),
    };
    let written = db.store().write(|tx| {
        tx.put_at(&db.tables().door_status, &crate::host_db::only(), &row)?;
        Ok::<_, coqui_db::Error>(())
    });
    if let Err(error) = written {
        tracing::warn!("why the native door is shut could not be kept: {error}");
    }
}

/// Keeps why a `serve` ended in a failure as why the door is shut, for `hello` to say once no host holds `home`. Nothing is
/// written where a host does hold it: what it noted is the truth there.
pub(crate) fn note_failed_start(home: &Home, why: &str) {
    note_stopped(home, Some(&format!("Canoa did not start: {why}")));
}

/// Writes or clears the door's row for a home with no host.
fn note_stopped(home: &Home, why: Option<&str>) {
    // Clearing makes no database; a reason to keep does, in a home that is there.
    let held = home.dir().join(crate::host_db::FILE).is_file();
    if running(home) || !(held || why.is_some() && home.dir().is_dir()) {
        return;
    }
    if let Ok(db) = HostDb::open(Some(home.dir())) {
        note_door(&db, why);
    }
}

/// Why the host that holds `home` has no door, in the words it noted; none when it says the door is open, says nothing, or the
/// database cannot be read.
pub(crate) fn door_error(home: &Path) -> Option<String> {
    let db = crate::host_db::HostDb::open(Some(home)).ok()?;
    let status = db
        .store()
        .read(|tx| tx.get(&db.tables().door_status, &crate::host_db::only()))
        .ok()??;
    status
        .row
        .error
        .map(|text| text.chars().filter(|c| !c.is_control()).take(200).collect())
}

/// Binds a key paired through the door to the origin the browser gave the relay: the key is that extension's, and no other
/// origin may use it over the door. A key paired again replaces its row, so nothing of an earlier pairing is left.
///
/// # Errors
/// When the home's state database cannot be opened or written.
pub fn record_origin(home: &Path, peer: &str, origin: &str) -> io::Result<()> {
    let db = HostDb::open(Some(home)).map_err(|error| io::Error::other(error.to_string()))?;
    record_origin_in(&db, peer, origin)
}

/// [`record_origin`] in a database already open.
pub(crate) fn record_origin_in(db: &HostDb, peer: &str, origin: &str) -> io::Result<()> {
    let row = DoorOrigin {
        peer: peer.to_owned(),
        origin: origin.to_owned(),
        paired_at: crate::host_db::seconds(),
    };
    db.store()
        .write(|tx| tx.put(&db.tables().door_origins, &row).map(|_| ()))
        .map_err(|error| io::Error::other(error.to_string()))
}

/// Takes the origin of the key `peer` away, when it has one; a key revoked is bound to no extension. Whether there was one.
pub(crate) fn forget_origin(db: &HostDb, peer: &str) -> Result<bool, coqui_db::Error> {
    db.store()
        .write(|tx| tx.delete(&db.tables().door_origins, &[Cell::from(peer)]))
}

/// What a key is told when the door turns it away for having no extension recorded: the words a person reads where the extension
/// shows a refusal, in English and in Spanish.
fn pair_again_words() -> (String, String) {
    let name = canoa::brand::NAME;
    (
        format!(
            "This browser was paired with {name} before the pairing recorded which extension it belongs to, so it is turned away. Pair it once more: ask {name} on this computer for a PIN (Hosting, then Pair the browser extension) and type it in the extension."
        ),
        format!(
            "Este navegador se emparejó con {name} antes de que el emparejamiento guardara a qué extensión pertenece, así que se rechaza. Vuelve a emparejarlo: pide un PIN a {name} en este equipo (Alojamiento, luego Emparejar la extensión del navegador) y escríbelo en la extensión."
        ),
    )
}

/// What the first message of a key turned away says of itself: a program on the tools' wire names a `type`, a request an `id`.
#[derive(Default, Deserialize)]
struct FirstMessage {
    #[serde(rename = "type")]
    kind: Option<serde::de::IgnoredAny>,
    #[serde(default)]
    id: Value,
}

/// The refusal in the words of the tools' wire.
#[derive(Serialize)]
struct ToolsRefusal {
    #[serde(rename = "type")]
    kind: &'static str,
    why: String,
}

/// The refusal as the answer to a JSON-RPC request.
#[derive(Serialize)]
struct RequestRefusal {
    jsonrpc: &'static str,
    id: Value,
    error: RefusalError,
}

#[derive(Serialize)]
struct RefusalError {
    code: i32,
    message: String,
    data: RefusalWords,
}

#[derive(Serialize)]
struct RefusalWords {
    reason: &'static str,
    en: String,
    es: String,
}

/// The refusal of a key the door turns away for having no extension recorded, as an answer to `first`, what it sent first: a
/// program that speaks the tools' wire (`{"type": ...}`) is told `{"type": "refused", "why"}`; any other first message is answered
/// as a JSON-RPC request is, with an error whose `message` says English and then Spanish and whose `data` has each apart.
pub(crate) fn pair_again(first: Option<&[u8]>) -> Vec<u8> {
    let first: FirstMessage = first
        .and_then(|first| serde_json::from_slice(first).ok())
        .unwrap_or_default();
    let (en, es) = pair_again_words();
    let message = format!("{en}\n{es}");
    let said = if first.kind.is_some() {
        serde_json::to_vec(&ToolsRefusal {
            kind: "refused",
            why: message,
        })
    } else {
        serde_json::to_vec(&RequestRefusal {
            jsonrpc: "2.0",
            id: first.id,
            error: RefusalError {
                code: -32001,
                message,
                data: RefusalWords {
                    reason: "pair_again",
                    en,
                    es,
                },
            },
        })
    };
    said.unwrap_or_default()
}

/// Whether `peer` may use the door from `origin`: only a key paired through the door by the extension at that origin. A key
/// with no row (paired before the host kept origins, or another way) is refused, so is every key while the home's database cannot
/// be read, and the refusal says to pair the extension again.
#[must_use]
pub fn origin_allows(home: &Path, peer: &str, origin: &str) -> bool {
    HostDb::open(Some(home)).is_ok_and(|db| origin_allows_in(&db, peer, origin))
}

/// [`origin_allows`] in a database already open.
pub(crate) fn origin_allows_in(db: &HostDb, peer: &str, origin: &str) -> bool {
    let row = db
        .store()
        .read(|tx| tx.get(&db.tables().door_origins, &[Cell::from(peer)]));
    match row {
        Ok(row) => row.is_some_and(|stored| stored.row.origin == origin),
        Err(error) => {
            tracing::warn!(
                "the extensions' origins could not be read, so no key is let in: {error}"
            );
            false
        }
    }
}

/// Whether the other end of a stream is the user this process runs as.
pub(crate) fn same_user(identity: &OsIdentity) -> io::Result<bool> {
    Ok(identity.is_current_user()?.unwrap_or(false))
}

/// Whether a host holds the home now.
pub(crate) fn running(home: &Home) -> bool {
    matches!(home.probe(), Err(LockError::Held { .. }))
}

/// The most addresses `hello` names.
const MAX_HELLO_ADDRESSES: usize = 16;

/// This computer's name, as the system keeps it.
pub(crate) fn computer_name() -> Option<String> {
    #[cfg(unix)]
    let name = Some(
        rustix::system::uname()
            .nodename()
            .to_string_lossy()
            .into_owned(),
    );
    #[cfg(windows)]
    let name = std::env::var("COMPUTERNAME").ok();
    #[cfg(not(any(unix, windows)))]
    let name: Option<String> = None;
    name.map(|name| name.trim().to_ascii_lowercase())
        .filter(|name| !name.is_empty())
}

/// The addresses this computer is reached at from its network, in the order the system lists its interfaces: not loopback, not
/// link-local (nothing names a link-local address without a zone), not multicast or unspecified.
fn lan_addresses() -> Vec<String> {
    let Ok(interfaces) = if_addrs::get_if_addrs() else {
        return Vec::new();
    };
    let mut found: Vec<String> = Vec::new();
    for interface in interfaces {
        let address = interface.ip();
        let wanted = match address {
            std::net::IpAddr::V4(v4) => {
                !v4.is_loopback()
                    && !v4.is_link_local()
                    && !v4.is_multicast()
                    && !v4.is_unspecified()
            }
            std::net::IpAddr::V6(v6) => {
                !v6.is_loopback()
                    && !v6.is_multicast()
                    && !v6.is_unspecified()
                    && (v6.segments()[0] & 0xffc0) != 0xfe80
            }
        };
        let text = address.to_string();
        if wanted && !found.contains(&text) {
            found.push(text);
        }
        if found.len() == MAX_HELLO_ADDRESSES {
            break;
        }
    }
    found
}

/// What `hello` says of the computer the host runs on, so the extension counts an agent at one of these names as on this computer:
/// `{"hostname"?, "addresses": [...]}`. A claim, like the rest of `hello`, and one that only narrows what a page may do.
pub(crate) fn this_computer() -> Value {
    let mut claim = json!({ "addresses": lan_addresses() });
    if let Some(name) = computer_name() {
        let mut names = vec![name.clone()];
        names.extend(dns_name(&name).filter(|dns| *dns != name));
        claim["hostname"] = name.into();
        claim["hostnames"] = names.into();
    }
    claim
}

/// The name this computer has in the network's DNS, when it is one the system says: a domain's, which Windows keeps in
/// `USERDNSDOMAIN`; on Unix the node name already is whatever the system calls it, which may carry its domain.
fn dns_name(name: &str) -> Option<String> {
    #[cfg(windows)]
    {
        let domain = std::env::var("USERDNSDOMAIN").ok()?;
        let domain = domain.trim().trim_matches('.').to_ascii_lowercase();
        (!domain.is_empty()).then(|| format!("{name}.{domain}"))
    }
    #[cfg(not(windows))]
    {
        let _ = name;
        None
    }
}

/// Adds what [`this_computer`] says to a `hello` reply that does not already say it.
fn add_this_computer(reply: &mut Value) {
    if let (Value::Object(reply), Value::Object(names)) = (reply, this_computer()) {
        for (key, value) in names {
            reply.entry(key).or_insert(value);
        }
    }
}

/// What a relay answers to `hello`: the host's claim of itself, with `running`. A claim: nothing pins a key from it.
fn hello(home: &Home, origin: &str) -> Value {
    let claim = match knock(home.dir(), origin, HELLO) {
        Ok(Some(stream)) => read_frame(&stream, MAX_PREAMBLE)
            .ok()
            .flatten()
            .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok()),
        _ => None,
    };
    match claim {
        Some(Value::Object(mut claim)) if !claim.contains_key("error") => {
            claim.insert("reply".into(), "hello".into());
            claim.insert("running".into(), true.into());
            let mut reply = Value::Object(claim);
            add_this_computer(&mut reply);
            reply
        }
        _ => {
            let held = running(home);
            let mut reply = json!({ "reply": "hello", "running": held, "door": false });
            if held {
                // Canoa runs and the door is not open: say why, as far as the host could.
                let why = door_error(home.dir()).unwrap_or_else(|| {
                    "Canoa runs, but its door for browsers is not open".to_owned()
                });
                reply["why"] = why.into();
            }
            // No host holds the home: what the last one noted says why a start came to nothing.
            if !held
                && home.dir().join(crate::host_db::FILE).is_file()
                && let Some(why) = door_error(home.dir())
            {
                reply["why"] = why.into();
            }
            add_this_computer(&mut reply);
            reply
        }
    }
}

/// What `op:start` runs, kept in canoa.cfg's `[host.native]` (`program`, `args`) by `native install`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Launch {
    /// The program.
    pub program: PathBuf,
    /// Its arguments.
    #[serde(default)]
    pub args: Vec<String>,
}

fn native_dir(home: &Home) -> PathBuf {
    home.dir().join("native")
}

/// The table of canoa.cfg that holds the launch.
const LAUNCH_TABLE: [&str; 2] = ["host", "native"];

impl Launch {
    /// The launch `native install` recorded in `layers`' `[host.native]`.
    ///
    /// # Errors
    /// When none was recorded, or canoa.cfg cannot be read.
    pub fn read(layers: &Layers) -> io::Result<Self> {
        let store = FileStore::of(layers);
        let held = |key: &str| {
            store
                .get(
                    Key::new(LAUNCH_TABLE.iter().copied().chain([key])),
                    &crate::reach::host(),
                )
                .map_err(io::Error::other)
        };
        let program = held("program")?
            .value
            .and_then(|value| json_of(&value))
            .and_then(|value| value.as_str().map(PathBuf::from))
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "no program is recorded"))?;
        let args = held("args")?
            .value
            .and_then(|value| json_of(&value))
            .and_then(|value| serde_json::from_value(value).ok())
            .unwrap_or_default();
        Ok(Self { program, args })
    }

    fn write(&self, layers: &Layers) -> io::Result<()> {
        let program = self.program.to_string_lossy().into_owned();
        FileStore::of(layers)
            .change(
                Changes::of(vec![
                    Op::set(
                        LAUNCH_TABLE.iter().copied().chain(["program"]),
                        value_of(&json!(program)),
                    ),
                    Op::set(
                        LAUNCH_TABLE.iter().copied().chain(["args"]),
                        value_of(&json!(self.args)),
                    ),
                ]),
                &crate::reach::host(),
            )
            .map(|_| ())
            .map_err(io::Error::other)
    }

    /// Forgets the recorded launch.
    fn forget(layers: &Layers) -> io::Result<()> {
        FileStore::of(layers)
            .change(
                Changes::of(vec![
                    Op::remove(LAUNCH_TABLE.iter().copied().chain(["program"])),
                    Op::remove(LAUNCH_TABLE.iter().copied().chain(["args"])),
                ]),
                &crate::reach::host(),
            )
            .map(|_| ())
            .map_err(io::Error::other)
    }

    /// Starts the program detached from this process and from the job the browser put it in, so it outlives both. Returns its
    /// process id. Only when no host holds `home` now.
    ///
    /// # Errors
    /// When a host already holds the home, or the program cannot be started.
    pub fn start(&self, home: &Home) -> Result<u32, String> {
        if running(home) {
            return Err("Canoa is already running".to_owned());
        }
        // So what `hello` says next is this start's own.
        note_stopped(home, None);
        let mut command = Command::new(&self.program);
        command
            .args(&self.args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        detach(&mut command);
        match command.spawn() {
            Ok(child) => Ok(child.id()),
            // A browser's job may forbid leaving it: the process still starts, in the job.
            Err(error) if cfg!(windows) && error.kind() == io::ErrorKind::PermissionDenied => {
                let mut again = Command::new(&self.program);
                again
                    .args(&self.args)
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null());
                detach_in_job(&mut again);
                again
                    .spawn()
                    .map(|child| child.id())
                    .map_err(|error| format!("Canoa could not be started: {error}"))
            }
            Err(error) => Err(format!("Canoa could not be started: {error}")),
        }
    }
}

#[cfg(windows)]
fn detach(command: &mut Command) {
    use std::os::windows::process::CommandExt as _;
    const CREATE_BREAKAWAY_FROM_JOB: u32 = 0x0100_0000;
    command.creation_flags(crate::spawn::BACKGROUND | CREATE_BREAKAWAY_FROM_JOB);
}

#[cfg(windows)]
fn detach_in_job(command: &mut Command) {
    use std::os::windows::process::CommandExt as _;
    command.creation_flags(crate::spawn::BACKGROUND);
}

#[cfg(unix)]
fn detach(command: &mut Command) {
    use std::os::unix::process::CommandExt as _;
    command.process_group(0);
}

#[cfg(unix)]
fn detach_in_job(command: &mut Command) {
    detach(command);
}

/// The native messages a relay takes before a link is open.
struct Relay<W: Write + Send + 'static> {
    home: Home,
    layers: Layers,
    origin: String,
    output: Arc<Mutex<W>>,
}

impl<W: Write + Send + 'static> Relay<W> {
    fn say(&self, message: &Value) -> io::Result<()> {
        say(&self.output, message)
    }

    fn answer(&self, request: &Value) -> Option<Stream> {
        match request.get("op").and_then(Value::as_str) {
            Some("hello") => {
                self.say(&hello(&self.home, &self.origin)).ok()?;
                None
            }
            Some("start") => {
                let started = Launch::read(&self.layers)
                    .map_err(|_| "no program was registered to start Canoa".to_owned())
                    .and_then(|launch| launch.start(&self.home));
                let message = match started {
                    Ok(pid) => json!({ "reply": "start", "started": pid }),
                    Err(error) => json!({ "reply": "start", "error": error }),
                };
                self.say(&message).ok()?;
                None
            }
            Some("discover") => {
                // Canoa installed is enough: the search is the same call the host answers `discover/nearby` with, and it
                // reads only what this user's own processes advertised and what answers on the link.
                let found = crate::control::params::read::<discover::DiscoverParams>(
                    "discover/nearby",
                    request,
                )
                .map_err(|(_, error)| error)
                .map(|asked| serde_json::to_value(discover::nearby(&asked)).unwrap_or(Value::Null));
                let message = match found {
                    Ok(mut found) => {
                        found["reply"] = "discover".into();
                        found
                    }
                    Err(error) => json!({ "reply": "discover", "error": error }),
                };
                self.say(&message).ok()?;
                None
            }
            Some("open") => {
                let entry = request
                    .get("entry")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                match self.open(entry) {
                    Ok(stream) => Some(stream),
                    Err(error) => {
                        let _ = self.say(&json!({ "reply": "open", "error": error }));
                        None
                    }
                }
            }
            _ => {
                let _ = self.say(&json!({ "error": "unknown op" }));
                None
            }
        }
    }

    /// Asks the door for `entry`; the stream is the link, past its answer.
    fn open(&self, entry: &str) -> Result<Stream, String> {
        if entry.is_empty() || entry.len() > 256 {
            return Err("no such entry".to_owned());
        }
        open_entry(self.home.dir(), &self.origin, entry).map_err(|shut| match shut {
            Shut::NotRunning if entry == PAIR => {
                "Canoa is not waiting to pair a browser: ask it to show a PIN first".to_owned()
            }
            Shut::NotRunning => "Canoa is not running".to_owned(),
            Shut::Refused(why) => why,
        })
    }
}

fn say<W: Write>(output: &Mutex<W>, message: &Value) -> io::Result<()> {
    let mut output = output.lock().unwrap_or_else(PoisonError::into_inner);
    companion::write_message(&mut *output, message.to_string().as_bytes())
}

/// What the browser may send a relay: a question, or a piece of a link's bytes.
const MAX_FROM_BROWSER: usize = companion::MAX_REPLY + 1024;

/// Serves one native port: the browser's messages on `input`, answers and pieces on `output`, until either the browser or the
/// link ends. One port is one link.
///
/// # Errors
/// When the browser's stream fails or a message is longer than a browser sends.
pub fn relay<W: Write + Send + 'static>(
    home: &Home,
    layers: &Layers,
    origin: &str,
    input: &mut impl Read,
    output: W,
    ended: impl Fn() + Send + Sync + 'static,
) -> io::Result<()> {
    let relay = Relay {
        home: home.clone(),
        layers: layers.clone(),
        origin: origin.to_owned(),
        output: Arc::new(Mutex::new(output)),
    };
    let ended = Arc::new(ended);
    let mut link: Option<Arc<Stream>> = None;
    while let Some(message) = companion::read_message_up_to(input, MAX_FROM_BROWSER)? {
        let Ok(request) = serde_json::from_slice::<Value>(&message) else {
            relay.say(&json!({ "error": "not JSON" }))?;
            continue;
        };
        match &link {
            None => {
                if let Some(stream) = relay.answer(&request) {
                    let stream = Arc::new(stream);
                    link = Some(Arc::clone(&stream));
                    relay.say(&json!({ "reply": "open", "opened": true }))?;
                    let output = Arc::clone(&relay.output);
                    let ended = Arc::clone(&ended);
                    std::thread::Builder::new()
                        .name("canoa-relay".to_owned())
                        .spawn(move || pump_to_browser(&stream, &output, &*ended))?;
                }
            }
            Some(stream) => {
                // After the link is open the browser sends pieces of it and nothing else.
                let Some(piece) = request.get("d").and_then(Value::as_str) else {
                    relay.say(&json!({ "error": "a link is open: send its bytes" }))?;
                    continue;
                };
                let bytes = BASE64
                    .decode(piece.as_bytes())
                    .ok()
                    .filter(|bytes| bytes.len() <= MAX_PIECE)
                    .ok_or_else(|| {
                        io::Error::new(io::ErrorKind::InvalidData, "a piece no extension sends")
                    })?;
                if (&**stream).write_all(&bytes).is_err() {
                    let _ = relay.say(&json!({ "closed": true }));
                    return Ok(());
                }
            }
        }
    }
    if let Some(stream) = link {
        let _ = stream.shutdown();
    }
    Ok(())
}

/// Moves what the host sends to the browser, in pieces, until the link ends; it then tells the browser and calls `ended`
/// (the program ends), because one port is one link.
fn pump_to_browser<W: Write + Send>(stream: &Stream, output: &Mutex<W>, ended: &dyn Fn()) {
    let mut reader = stream;
    let mut buffer = vec![0_u8; MAX_PIECE];
    loop {
        match reader.read(&mut buffer) {
            Ok(0) | Err(_) => break,
            Ok(read) => {
                let piece = json!({ "d": BASE64.encode(&buffer[..read]) });
                if say(output, &piece).is_err() {
                    break;
                }
            }
        }
    }
    let _ = say(output, &json!({ "closed": true }));
    ended();
}

/// What `native install` was asked for.
#[derive(Clone, Debug, Default)]
#[non_exhaustive]
pub struct Install {
    /// The native host's name; [`HOST_NAME`] when `None`. Another name registers a host the extension does not look for.
    pub name: Option<String>,
    /// Extension ids besides [`KNOWN_EXTENSIONS`].
    pub extensions: Vec<String>,
    /// The browsers to register for; every one when empty.
    pub browsers: Vec<Browser>,
    /// What `op:start` runs.
    pub launch: Option<Launch>,
    /// A browser's `--user-data-dir` to register in too, for Chromium on Unix.
    pub profiles: Vec<PathBuf>,
}

impl Install {
    fn name(&self) -> &str {
        self.name.as_deref().unwrap_or(HOST_NAME)
    }
}

fn registration(home: &Home, program: &Path, options: &Install) -> Result<Registration, Error> {
    let mut extensions: Vec<String> = KNOWN_EXTENSIONS.iter().map(|id| (*id).to_owned()).collect();
    extensions.extend(options.extensions.iter().cloned());
    extensions.sort();
    extensions.dedup();
    let mut registration = Registration::new(
        options.name(),
        "Connects the Canoa browser extension to the Canoa on this computer",
        program,
    )?
    .extensions(extensions)
    .browsers(&options.browsers)
    .manifest_dir(native_dir(home));
    for profile in &options.profiles {
        registration = registration.profile(profile);
    }
    Ok(registration)
}

/// Registers `program` as the native host for this user, and records what `op:start` runs in `[host.native]`, unless the layers
/// of canoa.cfg already say it. Returns what it wrote.
///
/// # Errors
/// When a file or the registry refuses, or no browser profile exists to register in.
pub fn install(
    home: &Home,
    layers: &Layers,
    program: &Path,
    options: &Install,
) -> Result<Vec<String>, Error> {
    let registration = registration(home, program, options)?;
    fs::create_dir_all(native_dir(home)).map_err(|error| {
        Error::Discovery(format!("the native folder could not be made: {error}"))
    })?;
    let mut wrote = companion::install(&registration)?;
    // What a layer below the person's own already says is left to it, so their file does not pin it.
    if let Some(launch) = &options.launch
        && Launch::read(layers).ok().as_ref() != Some(launch)
    {
        launch.write(layers).map_err(|error| {
            Error::Discovery(format!("[host.native] could not be written: {error}"))
        })?;
        wrote.push("[host.native] program, args".to_owned());
    }
    Ok(wrote)
}

/// Removes what [`install`] wrote under `name`, and the launch recorded in `[host.native]`, leaving an empty `native` folder out.
///
/// # Errors
/// When a file exists and cannot be removed.
pub fn uninstall(
    home: &Home,
    layers: &Layers,
    name: Option<&str>,
    profiles: &[PathBuf],
) -> Result<(), Error> {
    companion::uninstall(name.unwrap_or(HOST_NAME), Some(&native_dir(home)), profiles)?;
    if let Err(error) = Launch::forget(layers) {
        return Err(Error::Discovery(format!(
            "[host.native] could not be cleared: {error}"
        )));
    }
    // Empty or not there; a folder with something else in it stays.
    let _ = fs::remove_dir(native_dir(home));
    Ok(())
}

/// Where the native host is registered, and what `op:start` would run.
#[derive(Debug)]
pub struct Status {
    /// Each manifest file and registry key that exists.
    pub registered: Vec<String>,
    /// What `op:start` runs, if a launch was recorded.
    pub launch: Option<Launch>,
    /// Whether a host holds the home.
    pub running: bool,
    /// Who holds it, by what it wrote: its name and process id.
    pub holder: Option<crate::home::Holder>,
    /// Why the running host could not open its door for browsers, when it could not.
    pub door_error: Option<String>,
}

/// What is registered for `name` and whether a host runs.
///
/// # Errors
/// When the registry cannot be read.
pub fn status(
    home: &Home,
    layers: &Layers,
    name: Option<&str>,
    profiles: &[PathBuf],
) -> Result<Status, Error> {
    Ok(Status {
        registered: companion::installed(
            name.unwrap_or(HOST_NAME),
            Some(&native_dir(home)),
            profiles,
        )?,
        launch: Launch::read(layers).ok(),
        running: running(home),
        holder: home.holder(),
        door_error: door_error(home.dir()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_preamble_names_what_it_opens_and_nothing_else_passes() {
        let ok = read_preamble(
            br#"{"canoa_native":1,"open":"@hello","origin":"chrome-extension://x/"}"#,
        )
        .unwrap();
        assert_eq!(ok.open, "@hello");
        assert_eq!(ok.origin, "chrome-extension://x/");
        for bad in [
            &br#"{"open":"x"}"#[..],
            br#"{"canoa_native":2,"open":"x"}"#,
            br#"{"canoa_native":1}"#,
            br#"{"canoa_native":1,"open":""}"#,
            b"not json",
        ] {
            assert!(read_preamble(bad).is_none());
        }
        let long = format!(r#"{{"canoa_native":1,"open":"{}"}}"#, "x".repeat(300));
        assert!(read_preamble(long.as_bytes()).is_none());
    }

    #[test]
    fn the_door_is_named_for_the_home_and_two_homes_have_two_doors() {
        let a = crate::test_isolation::temp_dir().join("canoa-door-a");
        let b = crate::test_isolation::temp_dir().join("canoa-door-b");
        assert_eq!(door_name(&a).unwrap(), door_name(&a).unwrap());
        assert_ne!(door_name(&a).unwrap(), door_name(&b).unwrap());
    }

    /// The Office add-in's COM library finds the door by making this name itself; its test holds the same vector.
    #[cfg(windows)]
    #[test]
    fn the_door_name_of_a_path_is_what_the_office_add_in_makes() {
        let name = door_name(Path::new(r"C:\canoa-test-home\x")).unwrap();
        assert_eq!(
            name,
            PipeName::named("canoa-native-ce53970373d8428b").unwrap()
        );
    }

    #[test]
    fn only_this_users_door_is_spoken_to() {
        let mut identity = OsIdentity::default();
        assert!(
            !same_user(&identity).expect("answers"),
            "a system that will not say is not trusted"
        );
        identity.user = Some("S-1-5-21-not-me".to_owned());
        assert!(
            !same_user(&identity).expect("answers"),
            "another user's door is not this user's"
        );
        identity.user = Some(coqui_transport_pipe::current_user().expect("this user"));
        assert!(same_user(&identity).expect("answers"));
    }

    const EXTENSION: &str = "chrome-extension://x/";

    #[test]
    fn a_key_with_no_origin_row_is_refused_at_the_door_and_one_with_a_row_only_from_its_origin() {
        let db = crate::host_db::HostDb::open(None).expect("a database in memory");
        assert!(
            !origin_allows_in(&db, "sha256:a", EXTENSION),
            "a key paired before the host kept origins, or another way, has none"
        );
        record_origin_in(&db, "sha256:a", EXTENSION).expect("recorded");
        assert!(origin_allows_in(&db, "sha256:a", EXTENSION));
        assert!(!origin_allows_in(&db, "sha256:a", "chrome-extension://y/"));
        assert!(!origin_allows_in(&db, "sha256:b", EXTENSION));
        // Paired again by another extension: the row is replaced, and nothing of the first pairing stays.
        record_origin_in(&db, "sha256:a", "chrome-extension://y/").expect("recorded");
        assert!(!origin_allows_in(&db, "sha256:a", EXTENSION));
        assert!(origin_allows_in(&db, "sha256:a", "chrome-extension://y/"));
    }

    #[test]
    fn a_database_that_cannot_be_read_admits_no_key_at_the_door_and_is_not_written_over() {
        let dir =
            crate::test_isolation::temp_dir().join(format!("canoa-origins-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("a folder");
        let file = dir.join(crate::host_db::FILE);
        fs::write(&file, "this is not a database").expect("a file");
        assert!(!origin_allows(&dir, "sha256:a", EXTENSION));
        assert!(record_origin(&dir, "sha256:a", EXTENSION).is_err());
        assert_eq!(
            fs::read_to_string(&file).expect("kept"),
            "this is not a database"
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_revoked_key_loses_its_origin_and_its_mark() {
        let dir =
            crate::test_isolation::temp_dir().join(format!("canoa-revoked-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("a folder");
        let own = crate::own::OwnKeys::at(&dir);
        record_origin(&dir, "sha256:a", EXTENSION).expect("recorded");
        record_origin(&dir, "sha256:b", EXTENSION).expect("recorded");
        own.set("sha256:a", true).expect("marked");
        own.revoked("sha256:a").expect("revoked");
        assert!(!origin_allows(&dir, "sha256:a", EXTENSION));
        assert!(!own.contains("sha256:a"));
        assert!(
            origin_allows(&dir, "sha256:b", EXTENSION),
            "another key keeps its own"
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_refusal_for_a_key_with_no_origin_is_said_in_english_and_spanish_and_answers_the_request() {
        let refusal: Value =
            serde_json::from_slice(&pair_again(Some(br#"{"id": 7, "method": "initialize"}"#)))
                .expect("json");
        assert_eq!(refusal["id"], 7);
        assert_eq!(refusal["error"]["data"]["reason"], "pair_again");
        let (en, es) = (
            refusal["error"]["data"]["en"].as_str().expect("English"),
            refusal["error"]["data"]["es"].as_str().expect("Spanish"),
        );
        assert!(en.contains("Pair it once more") && es.contains("Vuelve a emparejarlo"));
        let said = refusal["error"]["message"].as_str().expect("words");
        assert!(said.contains(en) && said.contains(es));
        // A program on the tools' wire is told in that wire's words.
        let told: Value =
            serde_json::from_slice(&pair_again(Some(br#"{"type": "register"}"#))).expect("json");
        assert_eq!(told["type"], "refused");
        assert!(told["why"].as_str().is_some_and(|why| why.contains(es)));
    }

    #[test]
    fn a_piece_and_its_message_fit_what_a_browser_takes() {
        let piece = json!({ "d": BASE64.encode(&vec![0xff_u8; MAX_PIECE]) }).to_string();
        assert!(piece.len() <= companion::MAX_REPLY, "{}", piece.len());
    }
}
