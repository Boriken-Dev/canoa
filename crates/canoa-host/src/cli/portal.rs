//! `canoa portal` and `canoa portal factor` CLI handlers.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "a command line names what it uses from std"
)]

use std::net::SocketAddr;
use std::path::PathBuf;

use super::commands::print;
use super::{Failed, Front};
use crate::portal::admin::{Files, table_of as portal_table_of};

/// What `canoa portal` takes.
#[derive(clap::Args, Debug)]
pub(super) struct PortalArgs {
    /// The canoa.cfg files whose `[portal]` table is the portal's settings, as `serve --config` names them (a list split at `;` on
    /// Windows and `:` elsewhere, the last highest); every key has a default. Without it the portal reads the installed and the
    /// system's canoa.cfg: a `[portal]` in the account's own file is ignored, since a person must not set what the portal enforces.
    #[arg(long, value_name = "FILES", env = canoa::brand::CONFIG)]
    config: Option<String>,
    /// The web app's build to serve, in place of the file's `site`.
    #[arg(long, value_name = "DIR")]
    site: Option<PathBuf>,
    /// A loopback TCP address to listen on too, in place of the file's `listen`: for development, since any local user can reach
    /// it and what it says of the browser's address is not believed.
    #[arg(long, value_name = "ADDRESS")]
    listen: Option<SocketAddr>,
    /// The Unix socket a proxy reaches the portal at, in place of the file's `socket`.
    #[arg(long, value_name = "PATH")]
    socket: Option<PathBuf>,
    /// Something to do for the portal's accounts instead of serving.
    #[command(subcommand)]
    action: Option<PortalAction>,
}

/// What `canoa portal` does besides serving. Run as the account the portal runs as, which owns the files it keeps.
#[derive(clap::Subcommand, Debug)]
enum PortalAction {
    /// The one-time codes the portal keeps: who has one, setting one up for a person, taking one away.
    Factor {
        #[command(subcommand)]
        action: FactorAction,
    },
    /// The passkeys the portal keeps: who has one, and taking one away. A person adds one on the portal's Passkeys page.
    Passkeys {
        #[command(subcommand)]
        action: PasskeyAction,
    },
    /// The certificates the portal keeps enrolled: whose record there is, and taking one away. A person enrols one on the
    /// portal's Certificate page.
    Certificates {
        #[command(subcommand)]
        action: CertificateAction,
    },
    /// The portal's settings, the `[portal]` table of the system's canoa.cfg (the last file `--config` names): read what the portal
    /// would run with, or change one key. Run as an account that may write that file.
    Config {
        #[command(subcommand)]
        action: ConfigAction,
    },
    /// The people's hosts the instance controller runs: which run, what each is doing, and ending one.
    Instances {
        #[command(subcommand)]
        action: InstanceAction,
    },
    /// The people the portal gives a slot, which names their instance and storage and is the slice of ids outside a container that
    /// is theirs, kept in the portal's database.
    People {
        #[command(subcommand)]
        action: PeopleAction,
    },
}

/// `canoa portal people`.
#[derive(clap::Subcommand, Debug)]
enum PeopleAction {
    /// Print one line for each person: their key, name, slot and the first id outside that is theirs.
    List,
    /// Print what of this machine's own accounts and sub-id ranges lies inside the ids the portal gives people. Nothing printed
    /// means nothing overlaps.
    Check,
    /// Take the person KEY (`uid:N` or `name:NAME`, as `list` shows it) out of the people, so they are a new person at their next
    /// sign-in. Refused while they have an instance or storage; their slot is never given again.
    Release {
        /// The person's key.
        key: String,
    },
    /// Read FILE, the file of people an earlier portal kept (`people.jsonl`), once, into an empty database: each person with their
    /// slot, and a counter past every slot and the file's own. It changes nothing when the file cannot be read (the line is named),
    /// names a key or a slot twice, or the database already holds people; run it as the portal's account, before the portal starts.
    Import {
        /// The old file of people.
        file: std::path::PathBuf,
    },
}

/// `canoa portal config`.
#[derive(clap::Subcommand, Debug)]
enum ConfigAction {
    /// Print the `[portal]` table the layers give, as one JSON object, or one key of it (`a.b` for a key inside a table).
    Get {
        /// The key; the whole table when it is left out.
        key: Option<String>,
    },
    /// Set one key of `[portal]` in the file that is written, after checking that the portal would take the whole table.
    Set {
        /// The key (`a.b` for a key inside a table).
        key: String,
        /// The value as JSON (`300`, `true`, `["a","b"]`, `{"k": 1}`), or text.
        #[arg(allow_hyphen_values = true)]
        value: String,
    },
    /// Take one key out of `[portal]`, so its default applies again.
    Unset {
        /// The key (`a.b` for a key inside a table).
        key: String,
    },
}

/// `canoa portal instances`.
#[derive(clap::Subcommand, Debug)]
enum InstanceAction {
    /// Print one line for each instance the controller made: the person, its state and, for one that runs, what its host says it
    /// is doing (`busy`, how long it has been idle, and what holds it).
    List,
    /// End NAME's instance now, busy or not. The person's files are not touched.
    Stop {
        /// The person, by name, as `list` shows it.
        name: String,
    },
}

/// `canoa portal passkeys`.
#[derive(clap::Subcommand, Debug)]
enum PasskeyAction {
    /// Print one line for each passkey: its account, id, label, the times it was added and last used, and whether it syncs between
    /// devices. No key is printed.
    List,
    /// Take one passkey, or every passkey of an account, away. The sessions a passkey opened end at their next use.
    Remove {
        /// The account, by name, as `list` shows it (an account that is gone still has its name).
        name: String,
        /// The passkey's id as `list` shows it; every passkey of the account when it is left out. An id is base64url and may start
        /// with a hyphen.
        #[arg(allow_hyphen_values = true)]
        id: Option<String>,
    },
}

/// `canoa portal certificates`.
#[derive(clap::Subcommand, Debug)]
enum CertificateAction {
    /// Print one line for each record of the certificate store: the name it is kept under, whether an administrator disabled
    /// it and whether it cannot be read. No fingerprint is printed.
    List,
    /// Take the record kept under NAME away, disabled or unreadable as it may be. The sessions its certificate opened end at their
    /// next use.
    Remove {
        /// The name the record is kept under, as `list` shows it (an account that is gone still has its name).
        name: String,
    },
}

/// `canoa portal factor`.
#[derive(clap::Subcommand, Debug)]
enum FactorAction {
    /// Print one line for each account that has a code set up or a setup waiting for its first code. No secret is printed.
    List,
    /// Begin a setup for NAME and print its link and recovery codes, once. The person (or you) confirms it with the first code
    /// from the app: run this again with `--code`. Nothing is a factor until then.
    Enrol {
        /// The account, by name.
        name: String,
        /// The first code from the app: confirms the setup that is waiting.
        #[arg(long, value_name = "CODE", allow_hyphen_values = true)]
        code: Option<String>,
    },
    /// Clear what the portal counted of NAME's failed second-step tries, and the provider's delay of the account. For a person who
    /// was locked out by someone else's guesses and has changed their password. A running portal acts on it at the account's next
    /// try.
    Unlock {
        /// The account, by name.
        name: String,
    },
    /// Remove an account's code, its recovery codes and any setup waiting. The sessions made with the code end at their next use,
    /// and the account is marked: it sets no code up for itself until you set one up with `enrol`. Change the account's
    /// password too: a code that had to be reset may have been lost with the password.
    Reset {
        /// The account, by name.
        #[arg(required_unless_present = "id")]
        name: Option<String>,
        /// The code's id as `list` shows it (`1000:alice`), for an account that is gone.
        #[arg(
            long,
            value_name = "ID",
            conflicts_with = "name",
            allow_hyphen_values = true
        )]
        id: Option<String>,
    },
}

/// The files `[portal]` is read from, lowest first, and the one `portal config` writes. With `--config` every file named is the
/// administrator's and the last is written; without it the installed and the system's canoa.cfg are read, the system's is
/// written, and the account's own file is left out.
fn portal_layers(args: &PortalArgs) -> Result<Files, Failed> {
    Files::resolve(args.config.as_deref()).map_err(Failed::usage)
}

/// Says that the account's own canoa.cfg holds a `[portal]` the portal does not read.
fn say_ignored(ignored: Option<PathBuf>, front: &dyn Front) -> Result<(), Failed> {
    if let Some(own) = ignored
        && portal_table_of(&own).map_err(Failed::usage)?.is_some()
    {
        front.say(&format!(
            "{} portal: ignoring [portal] in {}: it is read from the system's {} only, or from the files --config names",
            canoa::brand::PROGRAM,
            own.display(),
            canoa::brand::CONFIG_FILE
        ));
    }
    Ok(())
}

/// The settings `canoa portal` runs with: `[portal]` of the layers, then the command line over it.
fn portal_settings(
    args: &PortalArgs,
    front: &dyn Front,
) -> Result<crate::portal::Settings, Failed> {
    use crate::portal::Settings;
    let files = portal_layers(args)?;
    say_ignored(files.ignored.clone(), front)?;
    // The controller the portal builds (a cluster's kubeconfig) asks the policy these files put in force.
    let layers = crate::config::Layers::from_files(files.read.clone());
    canoa::policy::install(std::sync::Arc::new(
        crate::config::Config::policy_of_layers(&layers).map_err(Failed::usage)?,
    ));
    let table = guatiao::Value::from(files.table().map_err(Failed::usage)?);
    let mut settings =
        Settings::from_value(&table).map_err(|why| Failed::usage(format!("[portal] {why}")))?;
    if let Some(site) = &args.site {
        settings.site = Some(site.clone());
    }
    if let Some(listen) = args.listen {
        settings.listen = Some(listen);
    }
    if let Some(socket) = &args.socket {
        settings.socket = Some(socket.clone());
    }
    Ok(settings)
}

/// `canoa portal config`: reads and changes `[portal]` in the file the portal's administrator writes.
fn portal_config(
    args: &PortalArgs,
    action: &ConfigAction,
    front: &dyn Front,
) -> Result<(), Failed> {
    use canoa::config_store::{Changes, ConfigStore as _, Op, value_of};
    let files = portal_layers(args)?;
    say_ignored(files.ignored.clone(), front)?;
    let target = files.write.clone();
    let merged = files.table().map_err(Failed::usage)?;
    let path_of = |key: &str| -> Result<Vec<String>, Failed> {
        let keys: Vec<String> = key.split('.').map(str::to_owned).collect();
        if keys.iter().any(String::is_empty) {
            return Err(Failed::usage("a key is words joined by dots"));
        }
        Ok(keys)
    };
    match action {
        ConfigAction::Get { key } => {
            // A table the portal would refuse to start with is not printed as if it were one it runs.
            let merged = guatiao::Value::from(merged);
            let settings = crate::portal::Settings::from_value(&merged).map_err(|why| {
                Failed::usage(format!("[portal] {why}: the portal would refuse to start"))
            })?;
            settings
                .check_helper()
                .map_err(|why| Failed::usage(format!("{why}: the portal would refuse to start")))?;
            let mut here = canoa::config_store::json_of(&merged)
                .ok_or_else(|| Failed::run("[portal]: holds a value JSON cannot"))?;
            if let Some(key) = key {
                for word in path_of(key)? {
                    here = here
                        .get(&word)
                        .cloned()
                        .ok_or_else(|| Failed::run(format!("{key}: not set")))?;
                }
            }
            print(front, &here.to_string())
        }
        ConfigAction::Set { key, value } => {
            let keys = path_of(key)?;
            let json: serde_json::Value = serde_json::from_str(value)
                .unwrap_or_else(|_| serde_json::Value::String(value.clone()));
            let mut after = merged;
            let set = value_of(&json);
            let held =
                crate::format::unset(&set).ok_or_else(|| Failed::usage("a null is no setting"))?;
            set_in(&mut after, &keys, held);
            crate::portal::Settings::from_value(&guatiao::Value::from(after))
                .map_err(|why| Failed::usage(format!("{key}: not taken: {why}")))?;
            crate::config_store::FileStore::at(&target)
                .change(
                    Changes::of(vec![Op::set(portal_path(&keys), set)]),
                    &crate::reach::host(),
                )
                .map_err(|error| Failed::run(format!("{}: {error}", target.display())))?;
            print(
                front,
                &serde_json::json!({"set": key, "file": target}).to_string(),
            )
        }
        ConfigAction::Unset { key } => {
            let keys = path_of(key)?;
            crate::config_store::FileStore::at(&target)
                .change(
                    Changes::of(vec![Op::remove(portal_path(&keys))]),
                    &crate::reach::host(),
                )
                .map_err(|error| Failed::run(format!("{}: {error}", target.display())))?;
            print(
                front,
                &serde_json::json!({"unset": key, "file": target}).to_string(),
            )
        }
    }
}

/// The path of a key of `[portal]` from the top of canoa.cfg.
fn portal_path(keys: &[String]) -> impl Iterator<Item = &str> {
    core::iter::once("portal").chain(keys.iter().map(String::as_str))
}

/// Puts `value` at `keys` below `[portal]`'s table, making the tables on the way.
fn set_in(table: &mut guatiao::Map, keys: &[String], value: guatiao::Value) {
    let Some((first, rest)) = keys.split_first() else {
        return;
    };
    if rest.is_empty() {
        table.set(first, value);
        return;
    }
    let mut inner = table
        .remove(first)
        .and_then(|held| guatiao::Map::try_from(held).ok())
        .unwrap_or_default();
    set_in(&mut inner, rest, value);
    table.set(first, inner);
}

/// `canoa portal factor`: an administrator's way to set up, list and reset one-time codes, in the files the portal reads.
fn portal_factor(
    settings: &crate::portal::Settings,
    action: &FactorAction,
    front: &dyn Front,
) -> Result<(), Failed> {
    use crate::portal::{Accounts as _, FactorError, FactorStanding, Held};
    let access = crate::portal::Access::new(settings).map_err(Failed::usage)?;
    // Before anything is written: a code file made by another account is one the portal cannot read.
    access.check_code_files_owned().map_err(Failed::usage)?;
    if access.factor_standing("", 0) == FactorStanding::Unsupported {
        return Err(Failed::usage(
            "no authenticator keeps one-time codes: name a provider that does (`coqui_access_totp`) in `authenticators`",
        ));
    }
    let failed = |error: FactorError| match error {
        FactorError::Unsupported => Failed::usage("this portal keeps no one-time codes"),
        FactorError::NothingWaiting => Failed::run(
            "no setup is waiting for NAME, or it timed out: run `factor enrol NAME` without `--code` first",
        ),
        FactorError::Wrong => Failed::run("that code was not accepted"),
        FactorError::Held(held) => Failed::run(match held {
            Held::Unowned | Held::Unreadable => {
                "the code record kept for NAME cannot be used (it says nothing of whose it is, or cannot be read): see `factor list` and take it away with `factor reset --id UID:NAME` first"
            }
            Held::Disabled => {
                "the code of NAME is disabled in the provider: a new one is not set up over it"
            }
            Held::Others => "the record is another account's",
            Held::Full => "the provider holds as many records as it may",
        }),
        FactorError::Failed(why) => Failed::run(why),
    };
    match action {
        FactorAction::List => {
            for entry in access.list_factors().map_err(Failed::run)? {
                print(
                    front,
                    &serde_json::json!({
                        "id": entry.id,
                        "user": entry.user,
                        "enrolled": entry.enrolled,
                        "disabled": entry.disabled,
                        "waiting": entry.waiting,
                        "reset": entry.reset,
                        "unreadable": entry.unreadable,
                        "unowned": entry.unowned,
                    })
                    .to_string(),
                )?;
            }
            Ok(())
        }
        FactorAction::Enrol { name, code } => {
            let (user, uid) = access.admitted(name).map_err(Failed::usage)?;
            if let Some(code) = code {
                access
                    .confirm_factor(&user, uid, code.trim())
                    .map_err(failed)?;
                // An administrator set it up: the account is no longer one that is waiting for them.
                access.clear_reset(uid).map_err(Failed::run)?;
                return print(
                    front,
                    &serde_json::json!({"enrolled": {"user": user}}).to_string(),
                );
            }
            let begun = access.begin_factor(&user, uid, false).map_err(failed)?;
            print(
                front,
                &serde_json::json!({"enrol": {
                    "user": user,
                    "uri": begun.uri,
                    "recovery_codes": begun.codes,
                }})
                .to_string(),
            )
        }
        FactorAction::Unlock { name } => {
            let (user, uid) = access.admitted(name).map_err(Failed::usage)?;
            access.unlock(&user, uid).map_err(Failed::run)?;
            print(
                front,
                &serde_json::json!({"unlock": {"user": user}}).to_string(),
            )
        }
        FactorAction::Reset { name, id } => {
            let (shown, had) = match (name, id) {
                (_, Some(id)) => (id.clone(), access.reset_by_id(id).map_err(Failed::usage)?),
                (Some(name), None) => {
                    let (user, uid) = access.admitted(name).map_err(Failed::usage)?;
                    (
                        user.clone(),
                        access.reset_factor(&user, uid).map_err(failed)?,
                    )
                }
                (None, None) => return Err(Failed::usage("name an account or `--id`")),
            };
            print(
                front,
                &serde_json::json!({"reset": {"account": shown, "had_one": had}}).to_string(),
            )
        }
    }
}

/// `canoa portal instances`: an administrator's way to see and end the hosts the controller runs.
fn portal_instances(
    settings: &crate::portal::Settings,
    action: &InstanceAction,
    front: &dyn Front,
) -> Result<(), Failed> {
    use canoa::instance_controller::{State, StatusOf, Stop};

    use crate::portal_link::introduction::{IntroductionAnswer, IntroductionRequest};
    let controller = crate::portal::build_controller(settings).map_err(Failed::usage)?;
    match action {
        InstanceAction::List => {
            for each in controller
                .list(&crate::reach::host())
                .map_err(|error| Failed::run(error.message()))?
            {
                let state = match each.state {
                    State::Absent => "absent",
                    State::Starting => "starting",
                    State::Running => "running",
                    State::Stopping => "stopping",
                    State::Exited { .. } => "exited",
                    State::Failed => "failed",
                    _ => "unknown",
                };
                let mut line = serde_json::json!({
                    "person": each.person_key,
                    "name": each.name,
                    "slot": each.slot,
                    "state": state,
                    "storage": {"persistent": each.storage.exists},
                });
                if each.state == State::Running {
                    let status = controller
                        .status(
                            StatusOf::of(&each.person_key, &each.name, each.slot),
                            &crate::reach::host(),
                        )
                        .ok();
                    let activity = status.and_then(|status| {
                        status.activity.or_else(|| {
                            let link = status.link?;
                            match crate::portal::ask_link(
                                &link,
                                status.secret.as_ref(),
                                &IntroductionRequest::Activity,
                            ) {
                                Ok(IntroductionAnswer::Activity { activity }) => Some(activity),
                                _ => None,
                            }
                        })
                    });
                    if let Some(activity) = activity {
                        line["activity"] = activity.to_json();
                    }
                }
                print(front, &line.to_string())?;
            }
            Ok(())
        }
        InstanceAction::Stop { name } => {
            let found = controller
                .list(&crate::reach::host())
                .map_err(|error| Failed::run(error.message()))?
                .into_iter()
                .find(|each| each.name == *name)
                .ok_or_else(|| Failed::run(format!("{name} has no instance")))?;
            controller
                .stop(
                    Stop::of(&found.person_key, &found.name, found.slot),
                    &crate::reach::host(),
                )
                .map_err(|error| Failed::run(error.message()))?;
            print(front, &serde_json::json!({"stopped": name}).to_string())
        }
    }
}

/// `canoa portal people`: the ledger of people, and what of the machine's own ids lies in the range the portal gives them.
fn portal_people(
    settings: &crate::portal::Settings,
    action: &PeopleAction,
    front: &dyn Front,
) -> Result<(), Failed> {
    let identity = &settings.instances.identity;
    let range = identity.range();
    match action {
        PeopleAction::List => {
            let Some(ledger) = open_people(settings, false)? else {
                return Ok(());
            };
            for each in ledger.list().map_err(Failed::run)? {
                let line = serde_json::json!({
                    "key": each.key,
                    "name": each.name,
                    "slot": each.slot,
                    "outer_start": range.start(each.slot),
                    "size": range.size,
                });
                print(front, &line.to_string())?;
            }
            Ok(())
        }
        PeopleAction::Check => {
            let read = |file: &str| std::fs::read_to_string(file).unwrap_or_default();
            for overlap in range.overlaps(
                &read("/etc/passwd"),
                &read("/etc/subuid"),
                &read("/etc/subgid"),
            ) {
                print(
                    front,
                    &serde_json::json!({"overlap": overlap, "from": range.base, "to": range.end()})
                        .to_string(),
                )?;
            }
            Ok(())
        }
        PeopleAction::Release { key } => {
            // Whoever has an instance or a volume still has a use for the slot that names it.
            let controller = crate::portal::build_controller(settings).map_err(Failed::usage)?;
            let held = controller
                .list(&crate::reach::host())
                .map_err(|error| Failed::run(error.message()))?;
            if let Some(each) = held.iter().find(|each| {
                each.person_key == *key
                    && (each.state != canoa::instance_controller::State::Absent
                        || each.storage.exists)
            }) {
                return Err(Failed::run(format!(
                    "{key} still has an instance or storage (slot {}): stop it and remove its storage first",
                    each.slot
                )));
            }
            let found = match open_people(settings, false)? {
                Some(ledger) => ledger.release(key).map_err(Failed::run)?,
                None => false,
            };
            print(
                front,
                &serde_json::json!({"released": key, "found": found}).to_string(),
            )
        }
        PeopleAction::Import { file } => {
            let text = std::fs::read_to_string(file).map_err(|error| {
                Failed::run(format!("{} cannot be read: {error}", file.display()))
            })?;
            let ledger = open_people(settings, true)?
                .ok_or_else(|| Failed::run("the portal's database cannot be made"))?;
            let imported = ledger
                .import(&text)
                .map_err(|error| Failed::run(format!("{}: {error}", file.display())))?;
            #[derive(serde::Serialize)]
            struct Imported {
                imported: usize,
                from: String,
            }
            let said = serde_json::to_string(&Imported {
                imported,
                from: file.display().to_string(),
            })
            .map_err(Failed::run)?;
            print(front, &said)
        }
    }
}

/// The people of the portal's database, for a command run as the portal's account: status 2 when the file belongs to another
/// account, which the portal could not open once the command had written to it. With `make` false a file that is not there yet
/// holds nobody and is not made.
fn open_people(
    settings: &crate::portal::Settings,
    make: bool,
) -> Result<Option<crate::portal::ledger::Ledger>, Failed> {
    use std::os::unix::fs::MetadataExt as _;
    let path = &settings.database;
    match std::fs::symlink_metadata(path) {
        Ok(meta) if meta.uid() != rustix::process::geteuid().as_raw() => {
            return Err(Failed::usage(format!(
                "{} belongs to another account (user id {}): run this command as the portal's account",
                path.display(),
                meta.uid()
            )));
        }
        Ok(_) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound && !make => return Ok(None),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => {
            return Err(Failed::run(format!("{}: {error}", path.display())));
        }
    }
    let (_, store) = crate::portal::database::open(path).map_err(Failed::run)?;
    Ok(Some(crate::portal::ledger::Ledger::new(
        store,
        settings.instances.identity.people,
    )))
}

/// `canoa portal passkeys`: an administrator's way to list and remove passkeys, in the files the portal reads.
fn portal_passkeys(
    settings: &crate::portal::Settings,
    action: &PasskeyAction,
    front: &dyn Front,
) -> Result<(), Failed> {
    use crate::portal::{Accounts as _, Method};
    let access = crate::portal::Access::new(settings).map_err(Failed::usage)?;
    if !access.methods().contains(&Method::Passkey) {
        return Err(Failed::usage(
            "this portal keeps no passkeys: name a provider that does (`coqui_access_passkey`) in `authenticators`",
        ));
    }
    // Before anything is written: a file made by another account is one the portal cannot read.
    access.check_passkey_files_owned().map_err(Failed::usage)?;
    match action {
        PasskeyAction::List => {
            for (account, passkeys) in access.list_passkeys().map_err(Failed::usage)? {
                for passkey in passkeys {
                    print(
                        front,
                        &serde_json::json!({
                            "user": account,
                            "id": passkey.id,
                            "label": passkey.label,
                            "added": passkey.made_unix,
                            "last_used": passkey.used_unix,
                            "synced": passkey.synced,
                            "disabled": passkey.disabled,
                        })
                        .to_string(),
                    )?;
                }
            }
            for name in unreadable_passkeys(&access)? {
                print_line(
                    front,
                    &RecordLine {
                        user: &name,
                        disabled: None,
                        unreadable: true,
                        unowned: None,
                    },
                )?;
            }
            // An account that says nothing of whose it is opens nothing, whatever passkeys it holds.
            for name in records_of(access.unowned_records(), "passkey")? {
                print_line(
                    front,
                    &RecordLine {
                        user: &name,
                        disabled: None,
                        unreadable: false,
                        unowned: Some(true),
                    },
                )?;
            }
            Ok(())
        }
        PasskeyAction::Remove { name, id } => {
            // An account whose record cannot be read holds no passkey that can be counted, and is still removed whole.
            let unreadable = id.is_none() && unreadable_passkeys(&access)?.contains(name);
            let removed = access
                .remove_passkeys_of(name, id.as_deref())
                .map_err(Failed::run)?;
            if unreadable {
                return print_line(
                    front,
                    &RemovedLine {
                        removed: Removed {
                            account: name,
                            unreadable: true,
                        },
                    },
                );
            }
            if removed == 0 {
                return Err(Failed::run(match id {
                    Some(_) => format!("{name} has no passkey with that id"),
                    None => format!("{name} has no passkeys"),
                }));
            }
            print(
                front,
                &serde_json::json!({"removed": {"account": name, "passkeys": removed}}).to_string(),
            )
        }
    }
}

/// The names of the passkey accounts the provider holds and cannot read.
fn unreadable_passkeys(access: &crate::portal::Access) -> Result<Vec<String>, Failed> {
    records_of(access.unreadable_records(), "passkey")
}

/// The keys of the records of `kind` in a listing by kind.
fn records_of(
    found: Vec<(&'static str, Result<Vec<String>, String>)>,
    kind: &str,
) -> Result<Vec<String>, Failed> {
    found
        .into_iter()
        .find(|(each, _)| *each == kind)
        .map_or(Ok(Vec::new()), |(_, keys)| keys.map_err(Failed::run))
}

/// `canoa portal certificates`: an administrator's way to list and remove enrolled certificates, in the files the portal reads.
fn portal_certificates(
    settings: &crate::portal::Settings,
    action: &CertificateAction,
    front: &dyn Front,
) -> Result<(), Failed> {
    let access = crate::portal::Access::new(settings).map_err(Failed::usage)?;
    // Before anything is written: a file made by another account is one the portal cannot read.
    access.check_pin_files_owned().map_err(Failed::usage)?;
    match action {
        CertificateAction::List => {
            for entry in access.list_pins().map_err(Failed::usage)? {
                print_line(
                    front,
                    &RecordLine {
                        user: &entry.user,
                        disabled: Some(entry.disabled),
                        unreadable: entry.unreadable,
                        unowned: Some(entry.unowned),
                    },
                )?;
            }
            Ok(())
        }
        CertificateAction::Remove { name } => {
            if !access.remove_pin(name).map_err(Failed::usage)? {
                return Err(Failed::run(format!("{name} has no enrolled certificate")));
            }
            print_line(
                front,
                &RemovedLine {
                    removed: Removed {
                        account: name,
                        unreadable: false,
                    },
                },
            )
        }
    }
}

/// A record of a factor's store, as an administrator's listing prints it.
#[derive(serde::Serialize)]
struct RecordLine<'a> {
    user: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    disabled: Option<bool>,
    unreadable: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    unowned: Option<bool>,
}

/// What `remove` took away.
#[derive(serde::Serialize)]
struct RemovedLine<'a> {
    removed: Removed<'a>,
}

#[derive(serde::Serialize)]
struct Removed<'a> {
    account: &'a str,
    #[serde(skip_serializing_if = "core::ops::Not::not")]
    unreadable: bool,
}

/// Prints `line` as one line of JSON.
fn print_line(front: &dyn Front, line: &impl serde::Serialize) -> Result<(), Failed> {
    print(
        front,
        &serde_json::to_string(line).map_err(|error| Failed::run(error.to_string()))?,
    )
}

pub(super) fn portal(args: &PortalArgs, front: &dyn Front) -> Result<(), Failed> {
    use crate::portal::Portal;
    // `config set` and `unset` change the table as it is, so they do not need it to be one the portal would run with.
    if let Some(PortalAction::Config { action }) = &args.action {
        return portal_config(args, action, front);
    }
    let settings = portal_settings(args, front)?;
    settings.check_helper().map_err(Failed::usage)?;
    match &args.action {
        Some(PortalAction::Factor { action }) => return portal_factor(&settings, action, front),
        Some(PortalAction::Passkeys { action }) => {
            return portal_passkeys(&settings, action, front);
        }
        Some(PortalAction::Certificates { action }) => {
            return portal_certificates(&settings, action, front);
        }
        Some(PortalAction::Instances { action }) => {
            return portal_instances(&settings, action, front);
        }
        Some(PortalAction::People { action }) => return portal_people(&settings, action, front),
        Some(PortalAction::Config { .. }) | None => {}
    }
    let (socket, tcp) = (settings.socket.clone(), settings.listen);
    let accounts = crate::portal::Access::new(&settings).map_err(Failed::usage)?;
    accounts.log_unreadable();
    // Before the portal answers anybody: the records made before owners were kept are claimed from what they hold.
    accounts.claim_owners();
    let controller = crate::portal::build_controller(&settings).map_err(Failed::usage)?;
    let portal =
        Portal::bind(settings, std::sync::Arc::new(accounts), controller).map_err(|error| {
            match error {
                crate::portal::PortalError::Listen(_) | crate::portal::PortalError::Database(_) => {
                    Failed::run(error)
                }
                _ => Failed::usage(error),
            }
        })?;
    let line = serde_json::json!({
        "portal": {
            "socket": socket,
            "listen": portal.local_addr().or(tcp).map(|address| address.to_string()),
        }
    });
    print(front, &line.to_string())?;
    portal.run();
    Ok(())
}
