//! `canoa accounts list|add|login|remove`: what a person does with accounts, and what an application hosting the library
//! runs as jobs. The credential never passes through a command line: a typed key is read from the terminal without echo,
//! or from standard input when that is not one.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "files, threads and channels are std's"
)]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use coqui_acp_api::guatiao::schema::{SchemaRef, inline_refs};
use coqui_acp_api::guatiao::{Alloc, FromValue, Map, Schema, ToValue, TryAsRef};

use coqui_acp_api::{AccountKindInfo, AccountProvider, LoginMethodInfo};

use super::login;
use super::machine_login::LoginFile;
use super::providers::{self, Listed};
use super::{Accounts, Refusal, check_settings};
use crate::cli::{Failed, Format, Front};
use crate::config::{AccountConfig, Config, EntryKind, Settings, check_label, is_built_in_harness};
use crate::control::typed_wire::Typed;
use crate::home::Home;
use crate::{kind, serve};

mod cfg;
mod interact;

/// What a sign-in runs through: an account provider, and the makers that route a method it does not list itself.
pub(crate) struct Signing<'a> {
    pub(crate) provider: &'a dyn AccountProvider,
    pub(crate) makers: &'a crate::makers::Makers,
    pub(crate) account: Option<(&'a Config, &'a AccountConfig)>,
}

impl<'a> From<&'a Listed> for Signing<'a> {
    fn from(listed: &'a Listed) -> Self {
        Self {
            provider: &*listed.provider,
            makers: &listed.makers,
            account: None,
        }
    }
}

#[cfg(test)]
pub(crate) use cfg::append_table;
pub(crate) use cfg::{
    Change, check_cfg, edit_cfg, read_cfg, remove_table, set_offered, set_pool, set_table,
};
use cfg::{append_account, append_login_dir, remove_account};
#[cfg(test)]
pub(crate) use cfg::{remove_entry, write_cfg};
pub(crate) use interact::{Event, Relay};
use interact::{cancel_on_input_closing, sign_in};

/// What a command works on.
pub(crate) struct Env<'a> {
    pub(crate) front: &'a dyn Front,
    pub(crate) config_path: PathBuf,
    pub(crate) config: Config,
    pub(crate) home: Home,
}

/// What a command works on, without a front: where canoa.cfg is written, what it says and the host's home.
#[derive(Clone, Copy)]
pub(crate) struct Cfg<'a> {
    pub(crate) config_path: &'a Path,
    pub(crate) config: &'a Config,
    pub(crate) home: &'a Home,
}

impl Env<'_> {
    pub(crate) fn cfg(&self) -> Cfg<'_> {
        Cfg {
            config_path: &self.config_path,
            config: &self.config,
            home: &self.home,
        }
    }
}

/// The provider of `harness`, as the first entry that runs it configures it, else the built-in one.
pub(crate) fn provider_for(config: &Config, harness: &str) -> Result<kind::Harness, Failed> {
    let entry = config.entries.iter().find(
        |entry| matches!(&entry.kind, EntryKind::Harness { harness: id, .. } if id == harness),
    );
    let (registry, settings, account_settings) = match entry.map(|entry| (entry, &entry.kind)) {
        Some((
            entry,
            EntryKind::Harness {
                origin,
                executable,
                options,
                settings,
                account_settings,
                ..
            },
        )) => {
            let checked = config.checked_origin(origin.as_ref());
            let registry = kind::registry(checked.as_ref()).map_err(Failed::run)?;
            let settings = serve::harness_settings(
                &registry,
                entry,
                harness,
                executable.as_ref(),
                options,
                settings.as_ref(),
            );
            (
                registry,
                settings,
                account_settings.clone().unwrap_or_default(),
            )
        }
        _ if is_built_in_harness(harness) => {
            let registry = kind::registry(None).map_err(Failed::run)?;
            let settings = serve::builtin_provider_settings(&registry, harness, None, None);
            (registry, settings, Settings::default())
        }
        _ => {
            return Err(Failed::usage(format!(
                "no entry runs a provider called {harness}: add an agent entry with harness = \"{harness}\" and its library or source"
            )));
        }
    };
    kind::Harness::new(
        &registry,
        harness,
        (&settings, &account_settings),
        false,
        Vec::new(),
        crate::makers::Makers::of(config),
    )
    .map_err(|error| Failed::run(format!("the {harness} provider is unusable: {error}")))
}

fn describe_methods(methods: &[LoginMethodInfo]) -> String {
    if methods.is_empty() {
        return "it has none".to_owned();
    }
    methods
        .iter()
        .map(|method| format!("{} ({})", method.id, method.title))
        .collect::<Vec<_>>()
        .join(", ")
}

/// `inputs` against the schema the method asks them by: each is one the method names, of its type, and none is a secret,
/// which is asked for and never taken from a command line.
fn check_inputs(
    method: &LoginMethodInfo,
    inputs: &serde_json::Map<String, serde_json::Value>,
) -> Result<(), Failed> {
    let schema = inline_refs(&method.inputs)
        .map_err(|_| Failed::run("the method's inputs cannot be read"))?;
    let secrets = crate::forms::Doc::new(schema.clone()).secrets();
    let schema = SchemaRef::new(&schema)
        .ok_or_else(|| Failed::run("the method's inputs are not a schema"))?;
    for (key, value) in inputs {
        if secrets.contains(key) {
            return Err(Failed::usage(format!(
                "{key} is a secret: the sign-in asks for it, and it is never taken from the command line"
            )));
        }
        let value = guatiao_serde::adapt::to_value_in(value, Alloc::rust())
            .map_err(|_| Failed::usage(format!("{key} cannot be set")))?;
        super::check_key(schema, key, &value, &format!("an input of {}", method.id))
            .map_err(Failed::usage)?;
    }
    Ok(())
}

/// `--input KEY=VALUE` as the sign-in's inputs.
pub(crate) fn inputs_of(
    pairs: &[String],
) -> Result<serde_json::Map<String, serde_json::Value>, Failed> {
    let mut map = serde_json::Map::new();
    for pair in pairs {
        let Some((key, value)) = pair.split_once('=') else {
            return Err(Failed::usage("--input is KEY=VALUE"));
        };
        map.insert(key.to_owned(), serde_json::Value::String(value.to_owned()));
    }
    Ok(map)
}

pub(crate) fn accounts_of(cfg: Cfg<'_>) -> Result<Arc<Accounts>, Failed> {
    Accounts::open(cfg.config, cfg.home.dir()).map_err(|error| Failed::run(error.to_string()))
}

/// How an account's login stands.
#[derive(Default)]
struct Stands {
    state: String,
    revision: u64,
    record: Option<super::Record>,
    holders: Vec<super::Holding>,
}

fn state_of(accounts: &Accounts, account: &AccountConfig) -> Stands {
    let only = |state: String| Stands {
        state,
        ..Stands::default()
    };
    if account.kind == coqui_acp_api::HARNESS_LOGIN {
        return only("signed in where it runs".to_owned());
    }
    match accounts.load(&account.id) {
        Ok(None) => only("needs sign-in".to_owned()),
        Ok(Some(record)) => {
            let holders = accounts.holders(&account.id).unwrap_or_default();
            let state = if record.needs_sign_in {
                "needs sign-in"
            } else if accounts.held(&account.id) {
                "in use"
            } else {
                "signed in"
            };
            Stands {
                state: state.to_owned(),
                revision: accounts.number_of(&account.id, &record.revision),
                record: Some(record),
                holders,
            }
        }
        Err(error) => only(format!("unreadable: {error}")),
    }
}

/// Why a harness cannot run a session on an account.
#[derive(serde::Serialize)]
pub(crate) struct Unfit {
    /// The harness; `None` when the reason holds for every one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) agent: Option<String>,
    pub(crate) why: String,
}

/// One account as `list` shows it.
#[derive(serde::Serialize)]
pub(crate) struct Row {
    pub(crate) name: String,
    /// The id of the account provider that made the account; empty when no provider this host can build makes its kind.
    pub(crate) provider: String,
    /// The harness the provider belongs to when it is an agent's own; `None` for a maker's account.
    pub(crate) agent: Option<String>,
    pub(crate) kind: String,
    pub(crate) id: String,
    pub(crate) state: String,
    pub(crate) revision: u64,
    pub(crate) expires_at: Option<String>,
    /// The account's types: every standard it works for, as its provider answers them for this account.
    pub(crate) types: Vec<String>,
    /// The harnesses that can run a session on the account: those that take one of its types, by the rule a session is started with.
    pub(crate) fits: Vec<String>,
    /// Why others are not in `fits`: the harnesses that take one of its types and still cannot, every harness when none can, or
    /// the one reason no harness is asked.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub(crate) unfit: Vec<Unfit>,
    /// Whether the host makes the account itself (the `local` of a harness that has a login of its own) and no canoa.cfg names
    /// it, so it can be neither removed nor signed in again.
    pub(crate) automatic: bool,
    /// What the person is told of the account's settings, such as an address that is plain http beyond this computer.
    pub(crate) warnings: Vec<String>,
    /// The account provider that made it when `[host.disabled]` leaves that provider off: the account stays in canoa.cfg, is not
    /// offered and cannot be signed in again until the provider is turned on.
    pub(crate) disabled: Option<String>,
    /// How the automatic `local` account signs in when it is the key of the environment that does (`environment key (ANTHROPIC_API_KEY)`:
    /// the variable's name, never its value); `None` for the login the program keeps for itself and for any other account.
    pub(crate) via: Option<String>,
    /// Why the provider could not say whether the login of the automatic `local` account is there, which is listed all the same;
    /// `None` for any other account and for a login that is.
    pub(crate) note: Option<String>,
    /// The network route the account's own requests leave by; `None` for the host's.
    pub(crate) route: Option<String>,
    /// The entry of `[secrets.providers]` and the item that keep the login, when canoa.cfg names them for this account.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) vault: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) item: Option<String>,
    /// How many may use the login at once, as canoa.cfg says, else as the login does.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) uses_at_once: Option<u64>,
    /// Whether sessions run on copies that cannot renew the login.
    #[serde(skip_serializing_if = "core::ops::Not::not")]
    pub(crate) session_copies: bool,
    /// Who holds the login now, here and on other computers that share its vault.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub(crate) holders: Vec<super::Holding>,
    /// Whether this saved account matches the CLI's login of the same harness.
    #[serde(skip_serializing_if = "core::ops::Not::not")]
    pub(crate) machine_login: bool,
}

/// Every account canoa.cfg names, with its state, then the automatic `local` account of each harness that has a login of its own.
/// A `local`'s `id` is the one usage is recorded and reported under, which tells the harnesses' apart.
pub(crate) fn rows(cfg: Cfg<'_>) -> Result<Vec<Row>, Failed> {
    Ok(rows_of(cfg, &accounts_of(cfg)?))
}

/// The kinds each account provider that `[host.disabled]` leaves off would make, by provider id, read from the libraries the host
/// has loaded: what says which of canoa.cfg's accounts the switch put out of reach.
pub(crate) fn kinds_of_off_providers(config: &crate::config::Config) -> Vec<(String, Vec<String>)> {
    let mut found: Vec<(String, Vec<String>)> = Vec::new();
    for (_, provider) in config
        .disabled
        .each()
        .filter(|(kind, _)| *kind == "account_provider")
    {
        for (_, registry) in crate::control::providers::loaded(config).iter() {
            let Ok(Some(made)) = crate::kind::account_instance_unchecked(
                registry,
                provider,
                &[],
                &crate::config::Settings::default(),
                &crate::config::Settings::default(),
            ) else {
                continue;
            };
            let Ok(offer) = made.offers() else {
                continue;
            };
            found.push((
                provider.to_owned(),
                offer.kinds.iter().map(|kind| kind.id.clone()).collect(),
            ));
            break;
        }
    }
    found
}

fn rows_of(cfg: Cfg<'_>, accounts: &Arc<Accounts>) -> Vec<Row> {
    let catalogs = super::matching::Catalogs::new(cfg.config);
    let off = kinds_of_off_providers(cfg.config);
    let mut machine_files = BTreeMap::new();
    let mut rows: Vec<Row> = cfg
        .config
        .accounts
        .iter()
        .map(|(name, account)| {
            let Stands {
                state,
                revision,
                record,
                holders,
            } = state_of(accounts, account);
            let said_uses = record.as_ref().and_then(|record| record.uses_at_once);
            let expires_at = record.as_ref().and_then(|record| record.expires_at.clone());
            let kind = catalogs.kind(account);
            let made = catalogs.made(&account.kind).map(|(made, _)| made);
            let agent = made.as_ref().and_then(|made| made.harness.clone());
            let machine_login = (|| {
                let harness = agent.as_deref()?;
                let record = record.as_ref().filter(|record| !record.needs_sign_in)?;
                let file = LoginFile::of(harness, &account.kind)?;
                let saved = record.parts.get(file.credential());
                let local = machine_files.entry(file).or_insert_with(|| {
                    matches!(catalogs.login(harness), Some(kind::Login::SignedIn(None)))
                        .then(|| file.machine())
                });
                Some(local.as_ref()?.matches(
                    file,
                    saved.map(|saved| saved.expose().as_str()),
                    &accounts.state_dir(&account.id),
                ))
            })()
            .unwrap_or(false);
            let disabled = made.is_none().then(|| {
                off.iter()
                    .find(|(_, kinds)| kinds.contains(&account.kind))
                    .map(|(provider, _)| provider.clone())
            });
            let disabled = disabled.flatten();
            let (fits, unfit) = match &kind {
                Some(info) => {
                    let judged = super::matching::judged(&catalogs, account, info);
                    let unfit = judged.unfit.into_iter().map(|(agent, why)| Unfit {
                        agent: Some(agent),
                        why,
                    });
                    (judged.fits, unfit.collect())
                }
                // A provider the person turned off is said by `disabled`.
                None if disabled.is_some() => (Vec::new(), Vec::new()),
                None => (
                    Vec::new(),
                    vec![Unfit {
                        agent: None,
                        why: format!(
                            "no account provider of this host makes accounts of kind {}",
                            account.kind
                        ),
                    }],
                ),
            };
            Row {
                name: name.clone(),
                agent,
                provider: made.map(|made| made.provider).unwrap_or_default(),
                kind: account.kind.clone(),
                id: account.id.clone(),
                state,
                revision,
                expires_at,
                types: kind
                    .as_ref()
                    .map(|info| info.provides.clone())
                    .unwrap_or_default(),
                fits,
                unfit,
                warnings: kind
                    .as_ref()
                    .map(|info| {
                        super::address_notes(
                            name,
                            info,
                            account.settings.as_ref(),
                            &cfg.config.policy,
                        )
                    })
                    .unwrap_or_default(),
                automatic: false,
                disabled,
                via: None,
                note: None,
                route: account.route.clone(),
                vault: account.keeping.vault.clone(),
                item: account.keeping.item.clone(),
                uses_at_once: account.keeping.uses_at_once.or(said_uses),
                session_copies: account.keeping.session_copies,
                holders,
                machine_login,
            }
        })
        .collect();
    for (harness, kind) in catalogs.locals() {
        let account = AccountConfig::local(&harness);
        let stands = state_of(accounts, &account);
        let login = catalogs.login(&harness);
        let (via, note) = login
            .as_ref()
            .map_or((None, None), |login| (login.via(), login.note()));
        rows.push(Row {
            name: coqui_acp_api::LOCAL_ACCOUNT.to_owned(),
            id: account.usage_id(),
            kind: kind.id,
            types: catalogs.login_standard(&harness).into_iter().collect(),
            provider: catalogs.provider_id_of(&harness).unwrap_or_default(),
            agent: Some(harness.clone()),
            fits: vec![harness],
            unfit: Vec::new(),
            state: stands.state,
            revision: stands.revision,
            expires_at: None,
            automatic: true,
            via,
            note,
            warnings: Vec::new(),
            disabled: None,
            route: None,
            vault: None,
            item: None,
            uses_at_once: None,
            session_copies: false,
            holders: Vec::new(),
            machine_login: false,
        });
    }
    rows
}

/// `canoa accounts list`.
pub(crate) fn list(env: &Env<'_>, format: Format) -> Result<(), Failed> {
    let accounts = accounts_of(env.cfg())?;
    // Configured accounts show what the home kept. Login folders also make a reading when the home has none that serves,
    // so a home with no runs' database gets one only when there is a folder to read.
    let folders = super::login_folders::all(
        env.cfg().config,
        &super::matching::Catalogs::new(env.cfg().config),
    );
    let runs = crate::run::dir(env.cfg().home.dir());
    let kept = runs.join(crate::run::records::FILE).exists();
    let book = (kept || !folders.is_empty())
        .then(|| {
            crate::run::seats::SeatBook::open(&runs, "list", None)
                .inspect_err(|error| tracing::warn!("no usage reading can be looked up: {error}"))
                .ok()
        })
        .flatten();
    let rows = rows_of(env.cfg(), &accounts);
    let logins: Vec<String> = rows
        .iter()
        .map(|row| crate::run::seats::login_named(&row.name, || row.id.clone()))
        .collect();
    let readings: Vec<_> = logins
        .iter()
        .map(|login| match &book {
            Some(book) => Some(crate::run::standing::kept_reading(book, login)),
            None if !kept => Some(crate::run::standing::Reading::default()),
            None => None,
        })
        .collect();
    // An account whose usage shows names its models too, from the list it gives now.
    let wanted: Vec<(String, AccountConfig)> = rows
        .iter()
        .zip(&readings)
        .filter(|(_, usage)| usage.as_ref().is_some_and(|usage| usage.read_at.is_some()))
        .filter_map(|(row, _)| {
            let account = if row.name == coqui_acp_api::LOCAL_ACCOUNT {
                row.agent.as_deref().map(AccountConfig::local)
            } else {
                env.cfg().config.accounts.get(&row.name).cloned()
            };
            Some((row.name.clone(), account?))
        })
        .collect();
    let listed = crate::options::account_listings(env.cfg().config, &accounts, &wanted);
    let catalogs = super::matching::Catalogs::new(env.cfg().config);
    let recent = std::cell::OnceCell::new();
    let now = crate::usage_splice::unix_now();
    for ((mut row, login), mut usage) in rows.into_iter().zip(logins).zip(readings) {
        if usage.as_ref().is_none_or(|usage| usage.windows.is_empty())
            && let Some(account) = env.cfg().config.accounts.get(&row.name)
            && catalogs.kind(account).is_some_and(|kind| kind.key)
        {
            usage.get_or_insert_with(Default::default).through_canoa = Some(
                recent
                    .get_or_init(|| crate::run::spending::Recent::read(env.cfg().home.dir(), now))
                    .account(&account.usage_id()),
            );
        }
        let models = wanted
            .iter()
            .position(|(name, account)| {
                *name == row.name
                    && (name != coqui_acp_api::LOCAL_ACCOUNT || account.usage_id() == row.id)
            })
            .map(|at| {
                let report = book
                    .as_ref()
                    .and_then(|book| book.reading(&login))
                    .filter(|last| last.why.is_none())
                    .and_then(|last| last.report);
                let now = crate::usage_splice::unix_now();
                Typed(crate::model_families::of(&listed[at], report.as_ref(), now))
            });
        // A login folder in an id is shown by its plain path; the reading above was looked up by the id as it is kept.
        row.id = crate::run::seats::shown_login(&row.id).into_owned();
        let line = match format {
            Format::Json => serde_json::to_string(&ListedRow {
                row: &row,
                login: &crate::run::seats::shown_login(&login),
                usage: usage.as_ref(),
                models: models.as_ref(),
            })
            .unwrap_or_default(),
            Format::Text => {
                let said = row.via.as_deref().or(row.note.as_deref());
                let line = format!("{} {} {} {}", row.name, row.provider, row.kind, row.state);
                let line = match said {
                    Some(said) => format!("{line} {said}"),
                    None => line,
                };
                match &usage {
                    Some(usage)
                        if usage.age_seconds.is_some()
                            || usage.failed.is_some()
                            || usage.through_canoa.is_some() =>
                    {
                        format!("{line} {}", crate::run::standing::left_text(usage))
                    }
                    _ => line,
                }
            }
        };
        env.front.print(&line).map_err(Failed::run)?;
        if format == Format::Text {
            if let Some(models) = &models {
                env.front
                    .print(&format!("  {}", crate::model_families::text(&models.0)))
                    .map_err(Failed::run)?;
            }
            for warning in &row.warnings {
                env.front
                    .print(&format!("non-default: {warning}"))
                    .map_err(Failed::run)?;
            }
            for holder in &row.holders {
                let does = if holder.renews { "renewed" } else { "used" };
                env.front
                    .print(&format!("  {does} by {}, hold {}", holder.name, holder.id))
                    .map_err(Failed::run)?;
            }
        }
    }
    let lines = crate::run::readings::through_any(book.as_ref(), || {
        login_folder_lines(env.cfg().config, &accounts, folders, format)
    });
    for line in lines {
        env.front.print(&line).map_err(Failed::run)?;
    }
    if format == Format::Text
        && let Some(note) = accounts.note()
    {
        env.front.print(note).map_err(Failed::run)?;
    }
    Ok(())
}

/// One account as `list --json` shows it: its row, the login its runs count on and what the home last read of that login.
#[derive(serde::Serialize)]
struct ListedRow<'a> {
    #[serde(flatten)]
    row: &'a Row,
    login: &'a str,
    /// `None` when the home's runs' database could not be opened.
    usage: Option<&'a crate::run::standing::Reading>,
    /// The model families the account offers, for an account whose usage shows.
    #[serde(skip_serializing_if = "Option::is_none")]
    models: Option<&'a Typed<crate::model_families::AccountModels>>,
}

/// One login folder as `list` shows it.
#[derive(serde::Serialize)]
struct FolderRow {
    #[serde(flatten)]
    folder: super::login_folders::LoginFolder,
    /// What its login has left, in thousandths of its most used window; `None` when that could not be read.
    left_permille: Option<u16>,
    /// Why what it has left could not be read.
    #[serde(skip_serializing_if = "Option::is_none")]
    unread: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    usage: Option<crate::run::standing::Reading>,
}

/// The login folders, each with whether canoa.cfg names it and what its login has left, read as an entry of its agent would read it.
fn login_folder_lines(
    config: &Config,
    accounts: &Arc<Accounts>,
    folders: Vec<super::login_folders::LoginFolder>,
    format: Format,
) -> Vec<String> {
    folders
        .into_iter()
        .map(|folder| {
            let read =
                crate::options::usage_in_folder(config, &folder.agent, &folder.folder, accounts);
            let last = crate::run::readings::current().and_then(|book| {
                let login = crate::kind::login_dir::usage_id(&folder.folder, &folder.agent);
                book.reading(&login)
            });
            let (left_permille, unread) = match &read {
                Ok(report) => (
                    super::login_folders::left_permille(report),
                    (!report.supported)
                        .then(|| report.unsupported_because.clone().unwrap_or_default()),
                ),
                Err(why) => (
                    last.as_ref()
                        .and_then(|last| last.report.as_ref())
                        .and_then(super::login_folders::left_permille),
                    last.as_ref()
                        .and_then(|last| last.why.clone())
                        .or_else(|| Some(why.clone())),
                ),
            };
            let mut folder = folder;
            folder.folder = crate::share::plain(&folder.folder).into_owned();
            let row = FolderRow {
                folder,
                left_permille,
                unread,
                usage: last.map(|last| crate::run::standing::reading_of(Some(last))),
            };
            match format {
                Format::Json => serde_json::to_string(&row).unwrap_or_default(),
                Format::Text => {
                    let named = row.folder.entry.as_ref().map_or_else(
                        || format!("not in {}", canoa::brand::CONFIG_FILE),
                        |entry| format!("agent {entry}"),
                    );
                    let left = if let Some(usage) = &row.usage {
                        crate::run::standing::left_text(usage)
                    } else if let Some(left) = row.left_permille {
                        format!("{}.{}% left", left / 10, left % 10)
                    } else if let Some(why) = &row.unread {
                        format!("left unknown; the newest reading failed: {why}")
                    } else {
                        "left unknown".to_owned()
                    };
                    format!(
                        "login-dir {} {} {named} {left}",
                        row.folder.agent,
                        row.folder.folder.display()
                    )
                }
            }
        })
        .collect()
}

/// `canoa accounts providers`: each account provider with the ways it signs in.
pub(crate) fn providers(env: &Env<'_>, format: Format) -> Result<(), Failed> {
    for listed in providers::all(&env.config) {
        let methods: Vec<&str> = listed
            .offer
            .logins
            .iter()
            .map(|method| method.id.as_str())
            .collect();
        let line = match format {
            Format::Json => serde_json::json!({
                "id": listed.id, "title": listed.title, "harness": listed.harness,
                "logins": methods,
            })
            .to_string(),
            Format::Text => format!("{} {} ({})", listed.id, listed.title, methods.join(", ")),
        };
        env.front.print(&line).map_err(Failed::run)?;
    }
    for (id, why) in crate::makers::unbuilt(&env.config) {
        let line = match format {
            Format::Json => serde_json::to_string(&Typed(NotOffered {
                id,
                not_offered: why,
            }))
            .map_err(|error| Failed::run(error.to_string()))?,
            Format::Text => format!("{id} not offered: {why}"),
        };
        env.front.print(&line).map_err(Failed::run)?;
    }
    Ok(())
}

/// A provider `accounts providers` lists with the reason this host does not offer it.
#[derive(ToValue, FromValue, Schema)]
#[map(crate = ::coqui_acp_api::guatiao)]
struct NotOffered {
    id: String,
    not_offered: String,
}

/// A lowercase version 4 UUID, which Canoa never gives to two accounts.
pub(crate) fn new_id() -> Result<String, Failed> {
    uuid_v4().map_err(Failed::run)
}

/// A lowercase version 4 UUID made from 128 random bits: the version digit and the variant's two bits are set, the rest is
/// random.
pub(crate) fn uuid_v4() -> Result<String, String> {
    let mut hex = coqui_access_kit::secret::identifier()?.into_bytes();
    hex[12] = b'4';
    let variant = char::from(hex[16]).to_digit(16).unwrap_or(0) & 0b11;
    hex[16] = b"89ab"[variant as usize];
    let hex = String::from_utf8(hex).map_err(|error| error.to_string())?;
    Ok(format!(
        "{}-{}-{}-{}-{}",
        &hex[..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..]
    ))
}

/// What a sign-in made, as the settings an account of that kind keeps in canoa.cfg.
fn settings_of(outcome: &coqui_acp_api::LoginOutcome) -> Result<Map, Failed> {
    TryAsRef::<Map>::try_as_ref(&outcome.settings)
        .cloned()
        .ok_or_else(|| Failed::run("the sign-in's settings are not a table"))
}

/// What a sign-in made or renewed, for the line that tells it.
#[derive(serde::Serialize)]
pub(crate) struct Added {
    pub(crate) name: String,
    pub(crate) provider: String,
    pub(crate) kind: String,
    pub(crate) id: String,
    pub(crate) label: Option<String>,
    pub(crate) checked: bool,
}

/// What runs a sign-in: the stored accounts, the provider and the method's id, and what it made.
pub(crate) type Signer<'a> =
    dyn FnMut(&Accounts, &Signing<'_>, &str) -> Result<coqui_acp_api::LoginOutcome, Failed> + 'a;

/// `canoa accounts add NAME --login-dir DIR [--agent AGENT]`: the agent entry `[host.agents.NAME]` running `agent` on the login
/// it keeps in `folder`. Nothing is signed in and no credential is read or stored: the folder holds the login.
pub(crate) fn add_login_dir(
    env: &Env<'_>,
    name: &str,
    folder: &Path,
    agent: Option<&str>,
    format: Format,
) -> Result<(), Failed> {
    let cfg = env.cfg();
    check_label(name).map_err(Failed::usage)?;
    if cfg.config.entry(name).is_some() {
        return Err(Failed::usage(format!("an agent called {name} exists")));
    }
    let folder = std::fs::canonicalize(folder)
        .ok()
        .filter(|folder| folder.is_dir())
        .ok_or_else(|| Failed::usage(format!("{} is no folder", folder.display())))?;
    let folder = crate::share::plain(&folder).into_owned();
    let vendors = crate::vendors::all();
    let named = folder
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or_default();
    let vendor = match agent {
        Some(agent) => vendors.iter().find(|vendor| vendor.agent == agent),
        None => vendors.iter().find(|vendor| {
            vendor.home_folder.is_some_and(|own| {
                let own = own.rsplit('/').next().unwrap_or(own);
                named.starts_with(own)
            })
        }),
    };
    let Some(vendor) = vendor else {
        return Err(Failed::usage(match agent {
            Some(agent) => format!("no agent called {agent}"),
            None => format!(
                "which agent's login {} holds is not plain from its name: name it with --agent",
                folder.display()
            ),
        }));
    };
    if vendor.home_variable.is_none() {
        return Err(Failed::usage(format!(
            "{} names its folder by no variable, so it cannot be run on another",
            vendor.title
        )));
    }
    append_login_dir(
        &crate::config_store::FileStore::at(cfg.config_path),
        name,
        vendor.agent,
        &folder,
    )?;
    let line = match format {
        Format::Json => serde_json::to_string(&super::login_folders::LoginFolder {
            agent: vendor.agent.to_owned(),
            folder: folder.clone(),
            entry: Some(name.to_owned()),
        })
        .unwrap_or_default(),
        Format::Text => format!("added {name} ({} on {})", vendor.agent, folder.display()),
    };
    env.front.print(&line).map_err(Failed::run)
}

/// `canoa accounts add NAME`.
pub(crate) fn add(
    env: &Env<'_>,
    name: &str,
    provider: &str,
    method: Option<&str>,
    inputs: &serde_json::Map<String, serde_json::Value>,
    (format, until_stdin_closes): (Format, bool),
) -> Result<(), Failed> {
    let added = add_with(
        env.cfg(),
        name,
        provider,
        method,
        inputs,
        &mut |accounts, provider, method| {
            let cancel = cancel_on_input_closing(env.front, until_stdin_closes)?;
            sign_in(env, accounts, provider, method, inputs, format, &cancel)
        },
    )?;
    let line = match format {
        Format::Json => serde_json::json!({"account": added}).to_string(),
        Format::Text => format!("added {name} ({})", added.kind),
    };
    env.front.print(&line).map_err(Failed::run)
}

/// Adds the account `name` through the account provider `provider`, by one of its own ways to sign in `method`, signing in through
/// `signer`.
pub(crate) fn add_with(
    cfg: Cfg<'_>,
    name: &str,
    provider: &str,
    method: Option<&str>,
    inputs: &serde_json::Map<String, serde_json::Value>,
    signer: &mut Signer<'_>,
) -> Result<Added, Failed> {
    check_label(name).map_err(Failed::usage)?;
    if name == coqui_acp_api::LOCAL_ACCOUNT {
        return Err(Failed::usage(format!(
            "{name} is taken: it is the automatic account of a harness that has a login of its own"
        )));
    }
    if cfg.config.accounts.contains_key(name) {
        return Err(Failed::usage(format!("an account called {name} exists")));
    }
    let listed = providers::find(cfg.config, provider)?;
    let methods = &listed.offer.logins;
    let Some(method) = method.and_then(|id| methods.iter().find(|method| method.id == id)) else {
        return Err(Failed::usage(format!(
            "--method is one of the ways {} signs in: {}",
            listed.title,
            describe_methods(methods)
        )));
    };
    crate::sources::account_programs::check(cfg.config, &listed, method)?;
    check_inputs(method, inputs)?;
    let accounts = accounts_of(cfg)?;
    let outcome = signer(&accounts, &Signing::from(&listed), &method.id)?;
    // A sign-in that made the agent's own login (Antigravity's, which the program stores for itself) adds nothing to canoa.cfg:
    // that login is the automatic `local` account its harness already has.
    if outcome.kind == coqui_acp_api::HARNESS_LOGIN
        && let Some(harness) = &listed.harness
    {
        crate::options::forget_listed(Some(harness), coqui_acp_api::LOCAL_ACCOUNT);
        return Ok(Added {
            name: coqui_acp_api::LOCAL_ACCOUNT.to_owned(),
            provider: listed.id.clone(),
            kind: outcome.kind.clone(),
            id: format!("{}:{harness}", coqui_acp_api::LOCAL_ACCOUNT),
            label: outcome.label.clone(),
            checked: outcome.checked,
        });
    }
    let kind = listed.offer.kind(&outcome.kind).ok_or_else(|| {
        Failed::run(format!(
            "the sign-in made a {} account, which the provider does not list",
            outcome.kind
        ))
    })?;
    let settings = settings_of(&outcome)?;
    check_account_settings(kind, &settings, &cfg.config.policy)?;
    let id = new_id()?;
    let expires = outcome.expires_at.clone();
    accounts
        .keep_signed_in(
            &id,
            super::Signed {
                name,
                kind: &outcome.kind,
                username: outcome.label.as_deref(),
            },
            outcome.credentials.expose(),
            expires,
        )
        .map_err(|error| Failed::run(error.to_string()))?;
    let account = AccountConfig {
        owner: None,
        kind: outcome.kind.clone(),
        id: id.clone(),
        settings: (!settings.is_empty()).then(|| Settings::new(settings)),
        route: None,
        keeping: crate::config::AccountKeeping::default(),
    };
    if let Err(failed) = append_account(
        &crate::config_store::FileStore::at(cfg.config_path),
        name,
        &account,
    ) {
        let _ = accounts.forget_credentials(&id);
        let _ = accounts.forget_directory(&id);
        return Err(failed);
    }
    Ok(Added {
        name: name.to_owned(),
        provider: listed.id.clone(),
        kind: outcome.kind.clone(),
        id,
        label: outcome.label.clone(),
        checked: outcome.checked,
    })
}

fn check_account_settings(
    kind: &AccountKindInfo,
    settings: &Map,
    policy: &canoa::policy::Policy,
) -> Result<(), Failed> {
    check_settings(kind, Some(&Settings::new(settings.clone())), policy)
        .map_err(|why| Failed::run(format!("the sign-in's settings are refused: {why}")))
}

/// `canoa accounts login NAME`: signing in again to an account that needs it.
pub(crate) fn login(
    env: &Env<'_>,
    name: &str,
    method: Option<&str>,
    inputs: &serde_json::Map<String, serde_json::Value>,
    (format, until_stdin_closes): (Format, bool),
) -> Result<(), Failed> {
    let added = login_with(
        env.cfg(),
        name,
        method,
        inputs,
        &mut |accounts, provider, method| {
            let cancel = cancel_on_input_closing(env.front, until_stdin_closes)?;
            sign_in(env, accounts, provider, method, inputs, format, &cancel)
        },
    )?;
    let line = match format {
        Format::Json => serde_json::json!({"account": {"name": name, "id": added.id}}).to_string(),
        Format::Text => format!("signed in {name}"),
    };
    env.front.print(&line).map_err(Failed::run)
}

/// Signs in again to the account `name`, through `signer`, holding the account while it does.
pub(crate) fn login_with(
    cfg: Cfg<'_>,
    name: &str,
    method: Option<&str>,
    inputs: &serde_json::Map<String, serde_json::Value>,
    signer: &mut Signer<'_>,
) -> Result<Added, Failed> {
    let account = cfg
        .config
        .accounts
        .get(name)
        .ok_or_else(|| Failed::usage(format!("no account called {name}")))?;
    let catalogs = super::matching::Catalogs::new(cfg.config);
    let (made, _) = catalogs.made(&account.kind).ok_or_else(|| {
        Failed::usage(format!(
            "no account provider this host can build makes a {} account",
            account.kind
        ))
    })?;
    let listed = providers::find(cfg.config, &made.provider)?;
    let making: Vec<&LoginMethodInfo> = listed
        .offer
        .logins
        .iter()
        .filter(|method| method.produces == account.kind)
        .collect();
    let method = match (method, making.as_slice()) {
        (Some(id), _) => making.iter().find(|method| method.id == id).copied(),
        (None, [only]) => Some(*only),
        (None, _) => None,
    };
    let Some(method) = method else {
        return Err(Failed::usage(format!(
            "--method is one of the ways to sign in to a {} account: {}",
            account.kind,
            making
                .iter()
                .map(|method| format!("{} ({})", method.id, method.title))
                .collect::<Vec<_>>()
                .join(", ")
        )));
    };
    crate::sources::account_programs::check(cfg.config, &listed, method)?;
    check_inputs(method, inputs)?;
    let accounts = accounts_of(cfg)?;
    let _lease = accounts.exclusive(&account.id).map_err(refused)?;
    let mut signing = Signing::from(&listed);
    signing.account = Some((cfg.config, account));
    let outcome = signer(&accounts, &signing, &method.id)?;
    if outcome.kind != account.kind {
        return Err(Failed::run(format!(
            "the sign-in made a {} account, and {name} is a {} one",
            outcome.kind, account.kind
        )));
    }
    accounts
        .keep_signed_in(
            &account.id,
            super::Signed {
                name,
                kind: &account.kind,
                username: outcome.label.as_deref(),
            },
            outcome.credentials.expose(),
            outcome.expires_at.clone(),
        )
        .map_err(|error| Failed::run(error.to_string()))?;
    Ok(Added {
        name: name.to_owned(),
        provider: listed.id.clone(),
        kind: account.kind.clone(),
        id: account.id.clone(),
        label: outcome.label.clone(),
        checked: outcome.checked,
    })
}

fn refused(refusal: Refusal) -> Failed {
    Failed::run(refusal.to_string())
}

/// `canoa accounts remove NAME`: forgets the credential and the account's state, and the account from canoa.cfg. Nothing is
/// signed out at the provider.
pub(crate) fn remove(env: &Env<'_>, name: &str) -> Result<(), Failed> {
    remove_with(env.cfg(), name)?;
    env.front
        .print(&format!("removed {name}"))
        .map_err(Failed::run)
}

pub(crate) fn free(env: &Env<'_>, name: &str, holder: &str) -> Result<(), Failed> {
    free_with(env.cfg(), name, holder)?;
    env.front
        .print(&format!("freed {name} of {holder}"))
        .map_err(Failed::run)
}

/// Ends the hold `holder` of the login of the account `name`, whichever program or computer has it. A session that still runs takes
/// its use again with its next extension, unless somebody else has it by then.
pub(crate) fn free_with(cfg: Cfg<'_>, name: &str, holder: &str) -> Result<(), Failed> {
    let account = cfg
        .config
        .accounts
        .get(name)
        .ok_or_else(|| Failed::usage(format!("no account called {name}")))?;
    let accounts = accounts_of(cfg)?;
    let holders = accounts.holders(&account.id);
    let holders = holders.map_err(|error| Failed::run(error.to_string()))?;
    if !holders.iter().any(|each| each.id == holder) {
        return Err(Failed::usage(format!(
            "nobody holds the login of {name} as {holder}: the account's list says who does"
        )));
    }
    let freed = accounts.free(&account.id, holder);
    freed.map_err(|error| Failed::run(error.to_string()))
}

/// Removes the account `name`, which no entry may offer and no connection may hold.
pub(crate) fn remove_with(cfg: Cfg<'_>, name: &str) -> Result<(), Failed> {
    if name == coqui_acp_api::LOCAL_ACCOUNT {
        return Err(Failed::usage(format!(
            "{name} is the automatic account of a harness that has a login of its own: there is nothing of it to remove"
        )));
    }
    let account = cfg
        .config
        .accounts
        .get(name)
        .ok_or_else(|| Failed::usage(format!("no account called {name}")))?;
    if let Some(entry) = cfg.config.entries.iter().find(|entry| {
        matches!(&entry.kind, EntryKind::Harness { accounts, .. } if accounts.iter().any(|offered| offered == name))
    }) {
        return Err(Failed::usage(format!(
            "entry {} offers {name}: take it out of that entry's accounts first",
            entry.name
        )));
    }
    if let Some((held, _)) = cfg
        .config
        .pools
        .iter()
        .find(|(_, pool)| pool.accounts.iter().any(|member| member == name))
    {
        return Err(Failed::usage(format!(
            "pool {held} holds {name}: take it out of that pool's accounts first"
        )));
    }
    let accounts = accounts_of(cfg)?;
    let lease = accounts.exclusive(&account.id).map_err(refused)?;
    use canoa::config_store::ConfigStore as _;
    let store = crate::config_store::FileStore::at(cfg.config_path);
    let key = canoa::config_store::Key::new(["host", "accounts", name]);
    let before = store
        .get(key, &crate::reach::host())
        .map_err(|error| Failed::run(error.to_string()))?
        .value;
    remove_account(&store, name)?;
    // The stored credential goes with the account; were it to stay, nothing would name it any more.
    if let Err(error) = accounts.forget_credentials(&account.id) {
        if let Some(before) = before {
            let _ = store.change(
                canoa::config_store::Changes::of(vec![canoa::config_store::Op::set(
                    ["host", "accounts", name],
                    before,
                )]),
                &crate::reach::host(),
            );
        }
        return Err(Failed::run(error.to_string()));
    }
    if let Err(error) = accounts.forget_directory(&account.id) {
        tracing::warn!("the directory of the removed account {name} could not be removed: {error}");
    }
    drop(lease);
    Ok(())
}

/// Runs a sign-in whose prompts a [`Relay`] carries, for a caller that shows them itself.
pub(crate) fn sign_in_relayed(
    accounts: &Accounts,
    provider: &Signing<'_>,
    method: &str,
    inputs: &serde_json::Map<String, serde_json::Value>,
    relay: Arc<Relay>,
) -> Result<coqui_acp_api::LoginOutcome, Failed> {
    login::sign_in(accounts, provider, method, inputs, relay, None)
        .map_err(|error| Failed::run(error.to_string()))
}
