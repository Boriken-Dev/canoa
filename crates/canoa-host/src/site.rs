//! A webpage's session works in a scratch folder the host makes for it. The page has no file system and names no path: its
//! `session/new` carries the site in `_meta`, and the host resolves `<Documents>/Canoa/scratch/<site>/<session>` itself (under
//! the entry's first working root when its roots leave Documents out), makes it and starts the agent there. Nothing a page or an agent sends becomes a path except through [`site_name`]: a host
//! name that is already one safe folder name, or nothing. The host makes no other folder.

use alloc::borrow::Cow;
use alloc::collections::{BTreeMap, BTreeSet};
use alloc::string::{String, ToString};
use alloc::sync::Arc;
use alloc::vec::Vec;
use std::path::{Component, Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};

use coqui_db::records::Filter;
use serde_json::{Map, Value, json};

use crate::host_db::{HostDb, SiteSession};
use crate::scope::{Scope, Verdict};
use crate::share;

/// The `_meta` key of a webpage's session request, whose value is `{"site": "<host name>"}`; the host's answer to
/// `session/new` carries the same key with `{"site", "id", "folder"}`.
pub const SITE_META: &str = "dev.boriken.canoa/site";

/// JSON-RPC's code for parameters the receiver will not take.
const INVALID_PARAMS: i64 = -32602;
/// How many site sessions one connection may have waiting for the agent's answer.
const MAX_PENDING: usize = 64;
/// The longest a whole host name may be, and its longest label (RFC 1035).
const MAX_NAME: usize = 253;
const MAX_LABEL: usize = 63;
/// The session request methods a site may name.
const NEW: &str = "session/new";
const REOPEN: [&str; 2] = ["session/load", "session/resume"];
/// Opens a session with what another holds.
const FORK: &str = "session/fork";
/// What a website is told of a session it may not open.
pub(crate) const NOT_ITS_OWN: &str =
    "this site did not open that session here, or somebody else has opened it since";

/// The only modes a client may choose for a session a site opened: each still asks. Anything else, a mode that does not ask
/// (`bypassPermissions`, `auto`, an agent's own name for one) and any value that is not a string, is refused.
const MODES_THAT_ASK: [&str; 6] = [
    "plan",
    "manual",
    "default",
    "accept_edits",
    "acceptEdits",
    "dontAsk",
];
/// The `_meta` key of an answer to `initialize` that carries this connection's approval token, and of a mode change that
/// carries it back. The token is made for the connection and given only in the sealed answer: the extension keeps it and removes
/// it before a page sees the answer, and removes every `_meta` a page sends, so only the extension can send a change with it.
pub const APPROVAL_META: &str = "dev.boriken.canoa/approval";
/// Option categories that cannot change whether the agent asks.
const OPEN_CATEGORIES: [&str; 2] = ["model", "thought_level"];

/// One connection's webpage sessions: the folders made for `session/new` requests the agent has not answered yet, and the
/// sessions the host has placed, whose mode a client may not change to one that skips permission prompts.
#[derive(Debug, Default)]
pub(crate) struct Sites {
    documents: Option<PathBuf>,
    pending: Mutex<BTreeMap<String, Value>>,
    placed: Mutex<BTreeSet<String>>,
    /// The category the agent gave each configuration option, learned from its answers and updates.
    categories: Mutex<BTreeMap<String, String>>,
    /// This connection's approval token (see [`APPROVAL_META`]); none when the host could not make one, and then none is accepted.
    approval: Option<String>,
    /// The ids of `initialize` requests waiting for their answer, which is where the token goes.
    initializing: Mutex<BTreeSet<String>>,
    /// Which sessions the connection may open; `None` leaves that unjudged.
    openings: Option<Openings>,
    /// The ids of a website's `session/new` requests waiting for the answer that names the session.
    opening: Mutex<BTreeSet<String>>,
}

/// Which sessions of an entry were started for a website, as one connection sees them. The agent of such a session never had the
/// MCP servers the person gave it for themselves, and what it holds is the website's: so a website opens again only a session of
/// its own, and only until anybody else opens it with an agent of theirs.
#[derive(Clone, Debug)]
pub(crate) struct Openings {
    db: Arc<HostDb>,
    entry: String,
    /// The website the connection is for; `None` for the person's own.
    website: Option<String>,
}

impl Openings {
    pub(crate) fn new(db: Arc<HostDb>, entry: String, website: Option<String>) -> Self {
        Self { db, entry, website }
    }

    /// Whether the connection may open `session` again; one that cannot be looked up is not a website's.
    fn admits(&self, session: &str) -> bool {
        self.website.is_none()
            || may_open(self.website.as_deref(), self.site_of(session).as_deref())
    }

    fn site_of(&self, session: &str) -> Option<String> {
        let key = [session.into(), self.entry.as_str().into()];
        self.db
            .store()
            .read(|tx| tx.get(&self.db.tables().site_sessions, &key))
            .inspect_err(|error| {
                tracing::warn!("the websites' sessions could not be read: {error}")
            })
            .ok()?
            .map(|stored| stored.row.site)
    }

    /// Records that `session` was started for the website; one that cannot be recorded is not opened again.
    fn started(&self, session: &str) {
        let Some(site) = self.website.as_deref().and_then(site_name) else {
            return;
        };
        let row = SiteSession {
            session: session.to_owned(),
            entry: self.entry.clone(),
            site: site.to_owned(),
        };
        let written = self
            .db
            .store()
            .write(|tx| tx.put(&self.db.tables().site_sessions, &row).map(|_| ()));
        if let Err(error) = written {
            tracing::warn!(
                "a website's session could not be recorded, so the website cannot open it again: {error}"
            );
        }
    }

    /// The person opens `session`, under whichever entry: it is no website's from here on.
    fn taken(&self, session: &str) {
        let table = &self.db.tables().site_sessions;
        let of_it = Filter::eq("session", session);
        let store = self.db.store();
        let taken = match store.read(|tx| tx.count(table, &of_it)) {
            Ok(0) => return,
            Ok(_) => store.write(|tx| tx.delete_where(table, &of_it).map(|_| ())),
            Err(error) => Err(error),
        };
        if let Err(error) = taken {
            tracing::warn!("a website may still open a session the person has opened: {error}");
        }
    }
}

/// Whether a connection for `asking` (`None` for the person's own) may open a session started for `site`.
pub(crate) fn may_open(asking: Option<&str>, site: Option<&str>) -> bool {
    asking.is_none_or(|asking| site_name(asking).is_some() && site == Some(asking))
}

/// A client's request, as far as the session it opens is read.
#[derive(serde::Deserialize)]
struct Opens {
    #[serde(default)]
    id: Option<Value>,
    #[serde(default)]
    method: Option<String>,
    #[serde(default)]
    params: Option<OpensParams>,
}

#[derive(serde::Deserialize)]
struct OpensParams {
    #[serde(rename = "sessionId", default)]
    session: Option<Value>,
}

/// A client message that names a site.
struct Request {
    id: Option<Value>,
    method: String,
    /// What the client called the site, untrusted.
    site: Option<String>,
    /// Canoa's own pages in the browser extension, which the extension marks itself and a page cannot: a person's own chat, not a
    /// site. Its sessions are not held to what a site's are.
    own: bool,
    value: Value,
}

impl Request {
    fn read(message: &[u8]) -> Option<Self> {
        // A cheap look first: most messages name no site.
        if !message
            .windows(SITE_META.len())
            .any(|window| window == SITE_META.as_bytes())
        {
            return None;
        }
        let value: Value = serde_json::from_slice(message).ok()?;
        let method = value.get("method")?.as_str()?;
        if method != NEW && !REOPEN.contains(&method) {
            return None;
        }
        let named = value.pointer("/params/_meta")?.get(SITE_META)?;
        Some(Self {
            id: value.get("id").cloned(),
            method: method.to_owned(),
            site: named.get("site").and_then(Value::as_str).map(str::to_owned),
            own: named.get("own") == Some(&Value::Bool(true)),
            value,
        })
    }
}

/// The `initialize` that opens a connection to an agent, as far as [`SITE_META`] is read.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Opening {
    /// The website the connection is for, as the browser extension marks one: its agent is started without the MCP servers the
    /// person gave it. `None` for the person's own, which the extension's own pages are too.
    pub(crate) website: Option<String>,
}

impl Opening {
    /// Reads `message`; `None` for one that is no `initialize`, or whose mark cannot be read, neither of which starts an agent.
    pub(crate) fn read(message: &[u8]) -> Option<Self> {
        let first = serde_json::from_slice::<First>(message).ok()?;
        let site = first.params.and_then(|params| params.meta?.site);
        (first.method == "initialize").then(|| Self {
            website: site
                .filter(|site| !site.own)
                .map(|site| site.site.unwrap_or_default()),
        })
    }
}

/// Whether the first message of a connection says it is a website's.
pub(crate) fn is_website(first: &[u8]) -> bool {
    Opening::read(first).is_some_and(|opening| opening.website.is_some())
}

/// A client's first message, as far as [`SITE_META`] is read.
#[derive(serde::Deserialize)]
struct First {
    method: String,
    #[serde(default)]
    params: Option<FirstParams>,
}

#[derive(serde::Deserialize)]
struct FirstParams {
    #[serde(rename = "_meta", default)]
    meta: Option<FirstMeta>,
}

#[derive(serde::Deserialize)]
struct FirstMeta {
    /// The key is [`SITE_META`].
    #[serde(rename = "dev.boriken.canoa/site", default)]
    site: Option<Whose>,
}

#[derive(serde::Deserialize)]
struct Whose {
    #[serde(default)]
    site: Option<String>,
    /// Whether it is the extension's own page and no website's.
    #[serde(default)]
    own: bool,
}

/// A folder chosen for a session.
struct Placed {
    folder: PathBuf,
    id: String,
    site: String,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Sites {
    pub(crate) fn new(documents: Option<PathBuf>) -> Self {
        Self {
            documents,
            pending: Mutex::new(BTreeMap::new()),
            placed: Mutex::new(BTreeSet::new()),
            categories: Mutex::new(BTreeMap::new()),
            approval: new_id(),
            initializing: Mutex::new(BTreeSet::new()),
            openings: None,
            opening: Mutex::new(BTreeSet::new()),
        }
    }

    /// These sites judging which sessions the connection opens by `openings`.
    #[must_use]
    pub(crate) fn opening(mut self, openings: Option<Openings>) -> Self {
        self.openings = openings;
        self
    }

    /// What `scope` makes of `message`, with a website's request for a session that is not its own refused.
    fn passed(&self, scope: &Scope, message: &[u8]) -> Verdict {
        let verdict = scope.check(message);
        let (Some(openings), Verdict::Forward(bytes)) = (&self.openings, &verdict) else {
            return verdict;
        };
        // What cannot be read here opens nothing: the scope has made it one object, whose parameters are one too.
        // typed-boundary: free-form the client's own request, passed on as it is
        let Ok(asked) = serde_json::from_slice::<Opens>(bytes) else {
            return verdict;
        };
        let method = asked.method.as_deref().unwrap_or_default();
        if method == NEW {
            if let (Some(_), Some(id)) = (&openings.website, &asked.id) {
                lock(&self.opening).insert(id.to_string());
            }
        } else if REOPEN.contains(&method) || method == FORK {
            let session = asked.params.and_then(|params| params.session);
            let session = session.as_ref().and_then(Value::as_str).unwrap_or_default();
            if !openings.admits(session) {
                return Verdict::Refuse(
                    asked
                        .id
                        .map(|id| crate::scope::error(&id, INVALID_PARAMS, NOT_ITS_OWN)),
                );
            }
            if openings.website.is_none() && method != FORK {
                openings.taken(session);
            }
        }
        verdict
    }

    /// A request to change a placed session's mode, or an option that could be one, to anything but a mode that still asks. A
    /// category the agent never gave is taken to be a mode's, as the scope does.
    fn unprompted_mode(&self, message: &[u8]) -> Option<Verdict> {
        let text = core::str::from_utf8(message).ok()?;
        if !text.contains("session/set_mode") && !text.contains("session/set_config_option") {
            return None;
        }
        let value: Value = serde_json::from_str(text).ok()?;
        let method = value.get("method")?.as_str()?;
        let params = value.get("params")?;
        let chosen = match method {
            "session/set_mode" => params.get("modeId"),
            "session/set_config_option" => {
                let option = params.get("configId").and_then(Value::as_str);
                let category = option.and_then(|id| lock(&self.categories).get(id).cloned());
                if category.is_some_and(|name| OPEN_CATEGORIES.contains(&name.as_str())) {
                    return None;
                }
                params.get("value")
            }
            _ => return None,
        };
        if !lock(&self.placed).contains(params.get("sessionId")?.as_str()?) {
            return None;
        }
        // The person was asked, in the extension's own window, and the extension says so with this connection's token.
        let approved = params
            .pointer("/_meta")
            .and_then(|meta| meta.get(APPROVAL_META))
            .and_then(Value::as_str);
        if approved.is_some() && approved == self.approval.as_deref() {
            return None;
        }
        if chosen
            .and_then(Value::as_str)
            .is_some_and(|name| MODES_THAT_ASK.contains(&name))
        {
            return None;
        }
        let reply = value.get("id").map(|id| {
            let why = "a session a site opened can be set only to a mode that still asks for permission";
            serde_json::to_vec(&json!({"jsonrpc": "2.0", "id": id, "error": {"code": INVALID_PARAMS, "message": why}}))
                .unwrap_or_default()
        });
        Some(Verdict::Refuse(reply))
    }

    /// Remembers the id of an `initialize` request, whose answer carries the approval token.
    fn note_initialize(&self, message: &[u8]) {
        if !message.windows(10).any(|window| window == b"initialize") {
            return;
        }
        let Ok(value) = serde_json::from_slice::<Value>(message) else {
            return;
        };
        if value.get("method").and_then(Value::as_str) == Some("initialize")
            && let Some(id) = value.get("id")
        {
            let mut waiting = lock(&self.initializing);
            if waiting.len() < 16 {
                waiting.insert(id.to_string());
            }
        }
    }

    /// Notes the category the agent gave each option in an answer or an update.
    fn learn_categories(&self, value: &Value) {
        let lists = [
            value.pointer("/result/configOptions"),
            value.pointer("/params/update/configOptions"),
        ];
        let mut known = lock(&self.categories);
        for option in lists
            .into_iter()
            .flatten()
            .filter_map(Value::as_array)
            .flatten()
        {
            if let (Some(id), Some(category)) = (
                option.get("id").and_then(Value::as_str),
                option.get("category").and_then(Value::as_str),
            ) && known.len() < 256
            {
                known.insert(id.to_owned(), category.to_owned());
            }
        }
    }

    /// What becomes of a client's message: [`Scope::check`], except that a session request naming a site gets the folder the
    /// host chose as its `cwd` (a `cwd` the client sent is replaced) and the folder is made once the scope has passed it. A
    /// site that is not a plain host name, or a folder to reopen outside the site's own, fails the request, and nothing is made.
    pub(crate) fn check(&self, scope: &Scope, message: &[u8]) -> Verdict {
        if let Some(refused) = self.unprompted_mode(message) {
            return refused;
        }
        self.note_initialize(message);
        let Some(request) = Request::read(message) else {
            return self.passed(scope, message);
        };
        let refuse = |why: &str| {
            Verdict::Refuse(request.id.as_ref().map(|id| {
                let reply = json!({"jsonrpc": "2.0", "id": id, "error": {"code": INVALID_PARAMS, "message": why}});
                serde_json::to_vec(&reply).unwrap_or_default()
            }))
        };
        let placed = match self.place(&request, scope.roots()) {
            Ok(placed) => placed,
            Err(why) => return refuse(why),
        };
        let mut value = request.value.clone();
        if let Some(params) = value.get_mut("params").and_then(Value::as_object_mut) {
            // A site names no directories of its own, which an agent may make writable without asking; the profile's skills
            // folders are added after this check.
            if !request.own {
                params.remove("additionalDirectories");
            }
            params.insert(
                "cwd".to_owned(),
                Value::String(placed.folder.to_string_lossy().into_owned()),
            );
        }
        let Ok(rewritten) = serde_json::to_vec(&value) else {
            return refuse("the request could not be written");
        };
        let bytes = match self.passed(scope, &rewritten) {
            Verdict::Forward(bytes) => bytes,
            refused @ Verdict::Refuse(_) => return refused,
        };
        if request.method != NEW
            && !request.own
            && let Some(session) = request
                .value
                .pointer("/params/sessionId")
                .and_then(Value::as_str)
        {
            lock(&self.placed).insert(session.to_owned());
        }
        if request.method == NEW {
            let mut pending = lock(&self.pending);
            if pending.len() >= MAX_PENDING {
                return refuse("too many sessions wait for the agent's answer");
            }
            let key = request.id.as_ref().map(ToString::to_string);
            if let Some(key) = key {
                pending.insert(
                    key,
                    json!({"site": placed.site, "id": placed.id, "folder": placed.folder.to_string_lossy(), "own": request.own}),
                );
            }
        }
        if make_private(&placed.folder).is_err() {
            lock(&self.pending).retain(|_, held| held["id"] != json!(placed.id));
            return refuse("the folder for this session could not be made");
        }
        Verdict::Forward(bytes)
    }

    /// The folder for the session `request` names. `roots` are the working roots the entry confines its clients to; none leaves
    /// them anywhere.
    fn place(&self, request: &Request, roots: &[PathBuf]) -> Result<Placed, &'static str> {
        let site = request
            .site
            .as_deref()
            .and_then(site_name)
            .ok_or("the site is not a host name that is safe as a folder name")?;
        let bases = self.bases(site, roots);
        if request.method == NEW {
            let beside = bases
                .first()
                .ok_or("this host has no Documents folder, and its working roots name no place for a session's folder")?;
            let id = new_id().ok_or("this host could not make a session id")?;
            return Ok(Placed {
                folder: beside.join(&id),
                id,
                site: site.to_owned(),
            });
        }
        // Reopening: the folder the host recorded, which must be one session's own under one of this site's bases.
        let named = request
            .value
            .pointer("/params/cwd")
            .and_then(Value::as_str)
            .ok_or("a session of a site is reopened in the folder it was made in")?;
        let folder = share::plain(Path::new(named)).into_owned();
        let not_ours = "that folder is not one this host made for this site";
        let id = bases
            .iter()
            .find_map(|beside| {
                let mut rest = folder.strip_prefix(beside).ok()?.components();
                match (rest.next(), rest.next()) {
                    (Some(Component::Normal(name)), None) => {
                        name.to_str().filter(|name| session_id(name))
                    }
                    _ => None,
                }
            })
            .ok_or(not_ours)?;
        Ok(Placed {
            id: id.to_owned(),
            folder,
            site: site.to_owned(),
        })
    }

    /// Where `site`'s session folders go, best first: `<Documents>/Canoa/scratch/<site>` when the entry's working `roots` hold it
    /// (or name none), and `<root>/Canoa/scratch/<site>` under each root otherwise, so a session of an entry confined to roots
    /// that leave Documents out still starts, in a place the entry already allows and no wider.
    fn bases(&self, site: &str, roots: &[PathBuf]) -> Vec<PathBuf> {
        let under = |parent: &Path| parent.join("Canoa").join("scratch").join(site);
        let documents = self
            .documents
            .clone()
            .or_else(system_documents)
            .map(|folder| under(&folder));
        let held = |folder: &Path| {
            roots.is_empty()
                || roots
                    .iter()
                    .any(|root| folder.starts_with(share::plain(root)))
        };
        let mut bases: Vec<PathBuf> = documents.into_iter().filter(|each| held(each)).collect();
        if !roots.is_empty() {
            bases.extend(roots.iter().map(|root| under(&share::plain(root))));
        }
        bases
    }

    /// The agent's message to the client, with the folder the host made added to its answer to a site's `session/new`. An
    /// answer to any other request carries none, whatever the agent wrote there.
    pub(crate) fn annotate<'a>(&self, message: &'a [u8]) -> Cow<'a, [u8]> {
        let named = message
            .windows(SITE_META.len())
            .any(|window| window == SITE_META.as_bytes());
        let options = message.windows(13).any(|window| window == b"configOptions");
        // A token anywhere but the answer to `initialize` is not the host's: whoever wrote it, it goes no further.
        let token = message
            .windows(APPROVAL_META.len())
            .any(|window| window == APPROVAL_META.as_bytes());
        if !named
            && !options
            && !token
            && lock(&self.pending).is_empty()
            && lock(&self.initializing).is_empty()
            && lock(&self.opening).is_empty()
        {
            return Cow::Borrowed(message);
        }
        let Ok(mut value) = serde_json::from_slice::<Value>(message) else {
            return Cow::Borrowed(message);
        };
        if options {
            self.learn_categories(&value);
        }
        if value.get("method").is_some() {
            return Cow::Borrowed(message);
        }
        let initialized = value
            .get("id")
            .is_some_and(|id| lock(&self.initializing).remove(&id.to_string()));
        let told = value
            .get("id")
            .and_then(|id| lock(&self.pending).remove(&id.to_string()));
        let opened = value
            .get("id")
            .is_some_and(|id| lock(&self.opening).remove(&id.to_string()));
        let Some(result) = value.get_mut("result").and_then(Value::as_object_mut) else {
            return Cow::Borrowed(message);
        };
        let session = result.get("sessionId").and_then(Value::as_str);
        // Before the website hears the session's name, so that it may open it again as soon as it does.
        if opened && let (Some(openings), Some(session)) = (&self.openings, session) {
            openings.started(session);
        }
        let told = told.map(|mut told| {
            (
                told.as_object_mut().and_then(|fields| fields.remove("own"))
                    == Some(Value::Bool(true)),
                told,
            )
        });
        if let Some((own, _)) = &told
            && !own
            && let Some(session) = session
        {
            lock(&self.placed).insert(session.to_owned());
        }
        let mut changed = false;
        if initialized && let Some(token) = &self.approval {
            let meta = result
                .entry("_meta")
                .or_insert_with(|| Value::Object(Map::new()));
            if let Some(meta) = meta.as_object_mut() {
                meta.insert(APPROVAL_META.to_owned(), Value::String(token.clone()));
                changed = true;
            }
        }
        if let Some(meta) = result.get_mut("_meta").and_then(Value::as_object_mut) {
            changed |= meta.remove(SITE_META).is_some();
            if !initialized {
                changed |= meta.remove(APPROVAL_META).is_some();
            }
        }
        if let Some((_, told)) = told {
            let meta = result
                .entry("_meta")
                .or_insert_with(|| Value::Object(Map::new()));
            if let Some(meta) = meta.as_object_mut() {
                meta.insert(SITE_META.to_owned(), told);
                changed = true;
            }
        }
        if !changed {
            return Cow::Borrowed(message);
        }
        serde_json::to_vec(&value).map_or(Cow::Borrowed(message), Cow::Owned)
    }
}

/// A new session id, as a version 4 UUID.
fn new_id() -> Option<String> {
    crate::accounts::commands::uuid_v4().ok()
}

/// Whether `name` is a session folder's name as the host makes it: letters, digits and hyphens, no longer than a UUID.
fn session_id(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 36
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
        && !is_device(name)
}

/// Makes `folder` and the folders above it, private to the user on Unix.
pub(crate) fn make_private(folder: &Path) -> std::io::Result<()> {
    let mut made = std::fs::DirBuilder::new();
    made.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut made, 0o700);
    made.create(folder)
}

/// Whether a label is a name Windows reserves for a device, which it reserves with an extension too.
fn is_device(label: &str) -> bool {
    let lower = label.to_ascii_lowercase();
    matches!(lower.as_str(), "con" | "prn" | "aux" | "nul")
        || ["com", "lpt"].iter().any(|prefix| {
            lower
                .strip_prefix(prefix)
                .is_some_and(|digit| matches!(digit.as_bytes(), [b'1'..=b'9']))
        })
}

/// `text` when it is already one safe folder name for a site, else nothing: lower case, an international name as punycode,
/// no port, path, credentials or trailing dot. Refused, never repaired: an empty name, one over 253 characters, an empty
/// label or one over 63, a label with anything but letters, digits and inner hyphens (so no `..`, separator, `:`, percent
/// sign, space or control character, and no IPv6 address), a first label Windows reserves as a device name, and a name of
/// numbers that is not an IPv4 address.
pub(crate) fn site_name(text: &str) -> Option<&str> {
    if text.is_empty() || text.len() > MAX_NAME {
        return None;
    }
    let mut numbers = true;
    for (at, label) in text.split('.').enumerate() {
        let bytes = label.as_bytes();
        let inner = |byte: u8| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-';
        let edge = |byte: u8| byte.is_ascii_lowercase() || byte.is_ascii_digit();
        if bytes.is_empty()
            || bytes.len() > MAX_LABEL
            || !bytes.iter().copied().all(inner)
            || !bytes.first().copied().is_some_and(edge)
            || !bytes.last().copied().is_some_and(edge)
        {
            return None;
        }
        if at == 0 && is_device(label) {
            return None;
        }
        numbers &= bytes.iter().all(u8::is_ascii_digit);
    }
    (!numbers || ipv4(text)).then_some(text)
}

/// Four numbers of 0 to 255, none with a leading zero.
fn ipv4(text: &str) -> bool {
    let parts: Vec<&str> = text.split('.').collect();
    parts.len() == 4
        && parts
            .iter()
            .all(|part| part.parse::<u8>().is_ok() && (part.len() == 1 || !part.starts_with('0')))
}

/// This machine's Documents folder as the system names it.
pub(crate) fn system_documents() -> Option<PathBuf> {
    let home = crate::user_home();
    let env = |name: &str| std::env::var(name).ok();
    let from_env = documents_in(env, home.clone(), None);
    if env("XDG_DOCUMENTS_DIR").is_some_and(|named| !named.is_empty()) {
        return from_env;
    }
    #[cfg(windows)]
    if let Some(known) = home
        .as_deref()
        .and_then(crate::store::footprint::real_documents)
    {
        return Some(known);
    }
    #[cfg(target_os = "linux")]
    {
        let config = env("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .or_else(|| home.as_ref().map(|home| home.join(".config")))?;
        let listed = std::fs::read_to_string(config.join("user-dirs.dirs")).ok();
        documents_in(env, home, listed.as_deref())
    }
    #[cfg(not(target_os = "linux"))]
    from_env
}

/// The Documents folder from `XDG_DOCUMENTS_DIR` in `env` (absolute, or from `$HOME`), else from the text of
/// `user-dirs.dirs`, else `Documents` in `home`.
pub(crate) fn documents_in(
    env: impl Fn(&str) -> Option<String>,
    home: Option<PathBuf>,
    user_dirs: Option<&str>,
) -> Option<PathBuf> {
    let listed = || {
        user_dirs?.lines().find_map(|line| {
            let value = line.trim().strip_prefix("XDG_DOCUMENTS_DIR")?;
            let value = value.trim_start().strip_prefix('=')?.trim();
            Some(value.trim_matches('"').to_owned())
        })
    };
    let named = env("XDG_DOCUMENTS_DIR")
        .filter(|named| !named.is_empty())
        .or_else(listed);
    if let Some(named) = named {
        let expanded = match (named.strip_prefix("$HOME"), &home) {
            (Some(rest), Some(home)) if rest.is_empty() || rest.starts_with('/') => {
                home.join(rest.trim_start_matches('/'))
            }
            _ => PathBuf::from(&named),
        };
        if expanded.is_absolute() {
            return Some(expanded);
        }
    }
    home.map(|home| home.join("Documents"))
}

#[cfg(test)]
mod tests;
