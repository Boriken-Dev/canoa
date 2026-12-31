//! The tables of canoa.cfg no dedicated page edits, described so that one generic editor can add, change and remove them: `config/advanced`
//! lists each with the guatiao schema of what it holds, the person's own values and what a lower layer gives, and `config/advanced_set`
//! writes or removes one table or entry through the configuration store.
//!
//! A table is listed here when the host reads it, so a key the host learns shows up in the editor with the one line that names it in
//! [`TABLES`], and `config::coverage_tests` fails when a key the host reads is in neither [`TABLES`], [`DEDICATED`] nor [`OWNED`].
#![allow(clippy::std_instead_of_alloc, reason = "the control channel is std's")]

use canoa::config_store::{Changes, Op, json_of, value_of};
use serde_json::{Value, json};

use super::advanced_rows::{
    Advanced, AdvancedChanged, AdvancedSetParams, ChangeParams, Changed, Inherited, LayerRow,
    Layers, TableRow,
};
use super::config::store_failed;
use super::{Files, Outcome, bad, refused};
use crate::control::params::{read, reply};

/// How a table holds what it holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Shape {
    /// One table of settings: `[host.web]`.
    Flat,
    /// A table of entries, each a table of the same settings, named by its key: `[host.tools.NAME]`.
    Entries,
    /// An array of tables: `[[host.openers]]`.
    List,
    /// A table of names, each one text: `[harnesses]`.
    Pairs,
}

/// What a setting holds, which says how its form shows it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    Bool,
    /// A whole number.
    Int,
    /// A number that may have a fraction: an amount of money.
    Number,
    Text,
    /// A list of text, one to a line.
    Lines,
    /// Free-form: a table or a list the host reads whatever its keys, shown and edited as JSON.
    Json,
}

/// One table the generic editor offers.
#[derive(Debug)]
pub(crate) struct Table {
    /// Where it is in canoa.cfg.
    pub(crate) path: &'static [&'static str],
    pub(crate) shape: Shape,
    /// Every key an entry of it takes.
    pub(crate) fields: &'static [(&'static str, Kind)],
}

use Kind::{Bool, Int, Json, Lines, Number, Text};

/// Every table the generic editor offers, with each key the host reads in it.
pub(crate) const TABLES: &[Table] = &[
    Table {
        path: &["harnesses"],
        shape: Shape::Pairs,
        fields: &[("value", Text)],
    },
    Table {
        path: &["assist_harness"],
        shape: Shape::Entries,
        fields: &[
            ("source", Text),
            ("title", Text),
            ("profile", Text),
            ("account", Text),
            ("model", Text),
            ("effort", Text),
        ],
    },
    Table {
        path: &["assist_pool"],
        shape: Shape::Flat,
        fields: &[("idle_seconds", Int), ("max_sessions", Int)],
    },
    Table {
        path: &["host"],
        shape: Shape::Flat,
        fields: &[
            ("origins", Lines),
            ("shell", Text),
            ("max_message_bytes", Int),
            ("daemon_wait_seconds", Int),
            ("link_idle_seconds", Int),
        ],
    },
    Table {
        path: &["host", "web"],
        shape: Shape::Flat,
        fields: &[
            ("dir", Text),
            ("listen", Text),
            ("cert", Text),
            ("key", Text),
            ("hosts", Lines),
            ("mode", Text),
            ("connect", Lines),
            ("office", Bool),
            ("office_frames", Lines),
            ("office_local", Bool),
            ("office_secret", Bool),
            ("max_connections", Int),
            ("max_connections_per_address", Int),
            ("connection_seconds", Int),
            ("max_request_bytes", Int),
            ("max_requests", Int),
            ("request_seconds", Int),
            ("idle_seconds", Int),
            ("send_seconds", Int),
            ("immutable_seconds", Int),
        ],
    },
    Table {
        path: &["host", "control"],
        shape: Shape::Flat,
        fields: &[
            ("listen", Text),
            ("grants", Json),
            ("max_records", Int),
            ("max_record_bytes", Int),
            ("max_upload_bytes", Int),
            ("max_upload_total_bytes", Int),
            ("max_uploads", Int),
            ("max_overlay_plans", Int),
            ("overlay_plan_seconds", Int),
        ],
    },
    Table {
        path: &["portal"],
        shape: Shape::Flat,
        fields: &[
            ("socket", Text),
            ("socket_group", Text),
            ("listen", Text),
            ("site", Text),
            ("database", Text),
            ("brand", Text),
            ("base_path", Text),
            ("adjust_contrast", Bool),
            ("instances", Json),
            ("pam_service", Text),
            ("account_check", Text),
            ("min_uid", Int),
            ("groups", Lines),
            ("authenticators", Json),
            ("sign_in_policy", Json),
            ("matcher", Json),
            ("certificate_header", Text),
            ("enrol_seconds", Int),
            ("pending_seconds", Int),
            ("max_pending_tries", Int),
            ("max_factor_failures_per_person", Int),
            ("max_factor_failures_per_day", Int),
            ("factor_day_seconds", Int),
            ("libraries_any_owner", Bool),
            ("hosts", Lines),
            ("trusted_proxies", Lines),
            ("client_address_header", Text),
            ("session_seconds", Int),
            ("idle_seconds", Int),
            ("start_seconds", Int),
            ("pair_seconds", Int),
            ("max_failures_per_pair", Int),
            ("max_failures_per_address", Int),
            ("slow_after_user_failures", Int),
            ("slow_seconds", Int),
            ("failure_window_seconds", Int),
            ("failure_floor_seconds", Int),
            ("max_connections", Int),
            ("max_sign_ins", Int),
            ("max_sessions", Int),
            ("max_passkey_ceremonies", Int),
            ("max_sessions_per_user", Int),
            ("max_hosts", Int),
            ("max_relays_per_user", Int),
            ("max_message_bytes", Int),
            ("ping_seconds", Int),
            ("request_seconds", Int),
            ("keep_alive_seconds", Int),
            ("max_requests", Int),
            ("office", Bool),
            ("office_frames", Lines),
            ("office_handoff_seconds", Int),
        ],
    },
    Table {
        path: &["host", "native"],
        shape: Shape::Flat,
        fields: &[
            ("enabled", Bool),
            ("control", Lines),
            ("asks", Bool),
            ("program", Text),
            ("args", Lines),
        ],
    },
    Table {
        path: &["host", "store"],
        shape: Shape::Flat,
        fields: &[
            ("protected", Lines),
            ("credential_variables", Lines),
            ("skill_folders", Lines),
            ("index_ttl", Int),
            ("index_cache_bytes", Int),
            ("latest_ttl", Int),
            ("models_ttl", Int),
            ("catalog_ttl", Int),
            ("refresh_every", Int),
            ("connect_timeout", Int),
            ("lookup_timeout", Int),
            ("tools", Bool),
            ("verify_copies", Bool),
        ],
    },
    Table {
        path: &["host", "content"],
        shape: Shape::Flat,
        fields: &[("ttl", Int), ("document_bytes", Int), ("cache_bytes", Int)],
    },
    Table {
        path: &["host", "delegate"],
        shape: Shape::Flat,
        fields: &[
            ("enabled", Bool),
            ("sources", Lines),
            ("roles", Lines),
            ("max_children", Int),
            ("max_running", Int),
            ("max_depth", Int),
            ("a2a", Lines),
            ("task_bytes", Int),
            ("result_bytes", Int),
            ("history_bytes", Int),
            ("context_bytes", Int),
            ("wait_seconds", Int),
            ("dial_seconds", Int),
            ("background_ask_seconds", Int),
            ("guidance", Bool),
        ],
    },
    Table {
        path: &["host", "kb"],
        shape: Shape::Flat,
        fields: &[
            ("tools", Bool),
            ("chunk_bytes", Int),
            ("overlap_bytes", Int),
            ("retry_seconds", Int),
            ("query_cache", Int),
            ("provider_seconds", Int),
        ],
    },
    Table {
        path: &["host", "kb", "embedder"],
        shape: Shape::Flat,
        fields: &[
            ("use", Text),
            ("model", Text),
            ("dimensions", Int),
            ("document_prefix", Text),
            ("query_prefix", Text),
        ],
    },
    Table {
        path: &["host", "kb", "ranker"],
        shape: Shape::Flat,
        fields: &[
            ("use", Text),
            ("model", Text),
            ("candidates", Int),
            ("timeout_seconds", Int),
            ("passage_chars", Int),
        ],
    },
    Table {
        path: &["host", "kb", "search"],
        shape: Shape::Flat,
        fields: &[("use", Text)],
    },
    Table {
        path: &["host", "mcp_list"],
        shape: Shape::Flat,
        fields: &[
            ("query_seconds", Int),
            ("max_items_per_server", Int),
            ("max_reply_bytes", Int),
        ],
    },
    Table {
        path: &["host", "usage"],
        shape: Shape::Flat,
        fields: &[("keep_days", Int), ("unknown_permille", Int)],
    },
    Table {
        path: &["host", "usage", "limits"],
        shape: Shape::Entries,
        fields: &[
            ("account", Text),
            ("profile", Text),
            ("bucket", Text),
            ("usd", Number),
            ("tokens", Int),
            ("window", Text),
            ("warn_permille", Int),
            ("stop_permille", Int),
        ],
    },
    Table {
        path: &["host", "worktrees"],
        shape: Shape::Flat,
        fields: &[("max_per_repository", Int), ("git_seconds", Int)],
    },
    Table {
        path: &["host", "assistant"],
        shape: Shape::Flat,
        fields: &[
            ("role", Text),
            ("entry", Text),
            ("preset", Text),
            ("folder", Text),
        ],
    },
    Table {
        path: &["host", "warm"],
        shape: Shape::Flat,
        fields: &[
            ("ahead", Int),
            ("idle", Int),
            ("memory_floor", Int),
            ("memory_check", Int),
        ],
    },
    Table {
        path: &["host", "sessions"],
        shape: Shape::Flat,
        fields: &[
            ("keep", Bool),
            ("idle_seconds", Int),
            ("log_entries", Int),
            ("log_bytes", Int),
        ],
    },
    Table {
        path: &["host", "reach"],
        shape: Shape::Flat,
        fields: &[
            ("max_handles", Int),
            ("max_buffered_bytes", Int),
            ("max_listing", Int),
        ],
    },
    Table {
        path: &["host", "history"],
        shape: Shape::Flat,
        fields: &[
            ("record", Bool),
            ("max_session_bytes", Int),
            ("max_sessions", Int),
            ("max_total_bytes", Int),
            ("attachment_bytes", Int),
            ("store", Text),
        ],
    },
    Table {
        path: &["host", "history", "stores"],
        shape: Shape::Entries,
        fields: &[
            ("provider", Text),
            ("settings", Json),
            ("enabled", Bool),
            ("library", Text),
            ("source", Text),
            ("source_settings", Json),
            ("import_search", Text),
        ],
    },
    Table {
        path: &["host", "tools"],
        shape: Shape::Entries,
        fields: &[
            ("program", Text),
            ("args", Lines),
            ("runs", Text),
            ("unasked", Text),
            ("prompt", Json),
            ("cancel", Json),
            ("resume_args", Lines),
            ("kinds", Json),
            ("max_sessions", Int),
            ("events", Json),
        ],
    },
    Table {
        path: &["host", "environments"],
        shape: Shape::Entries,
        fields: &[
            ("kind", Text),
            ("library", Text),
            ("source", Text),
            ("source_settings", Json),
            ("import_search", Text),
            ("exec_seconds", Int),
            ("output_bytes", Int),
            ("scrollback_bytes", Int),
            ("max_tool_sessions", Int),
            ("max_prepared", Int),
            ("prepared_seconds", Int),
            ("hook_read_ms", Int),
            ("hook_handlers", Int),
            ("hook_seconds", Int),
            ("settings", Json),
        ],
    },
    Table {
        path: &["host", "telemetry"],
        shape: Shape::Flat,
        fields: &[
            ("enabled", Bool),
            ("acknowledged", Text),
            ("record", Lines),
            ("stop_wait_seconds", Int),
        ],
    },
    Table {
        path: &["host", "telemetry", "exporters"],
        shape: Shape::Entries,
        fields: &[
            ("provider", Text),
            ("library", Text),
            ("source", Text),
            ("source_settings", Json),
            ("import_search", Text),
            ("settings", Json),
            ("queue", Int),
            ("batch_seconds", Int),
            ("sample", Number),
        ],
    },
    Table {
        path: &["host", "openers"],
        shape: Shape::List,
        fields: &[
            ("id", Text),
            ("label", Text),
            ("program", Text),
            ("args", Lines),
            ("item", Bool),
        ],
    },
];

/// The keys of a table the host reads that a dedicated page of the application edits, so the generic editor repeats them only as a
/// convenience. `(table, keys)`; `config::coverage_tests` checks every key the host reads is here, in [`TABLES`] or in [`OWNED`].
#[cfg(test)]
pub(crate) const DEDICATED: &[(&str, &[&str])] = &[
    (
        "(top level)",
        &[
            "host",
            "usage",
            "permissions",
            "settings",
            "agents",
            "profile",
            "overlays",
            "skill_pins",
            "project_trust",
            "loadouts",
            "defaults",
            "profiles",
            "secrets",
            // The knowledge search page edits the server it keeps; `[assist.OPERATION]` is edited as JSON until its own page.
            "assist",
            "sdk",
            "assist_harness",
            "assist_pool",
            // Settings' Notifications page edits the routes of each event and the notifier entries.
            "notifications",
            // Settings > Network edits the routes through `routes/*`.
            "network",
            // Settings, Scheduled tasks lists, adds and removes them through `schedules/*`.
            "schedules",
        ],
    ),
    (
        "schedules",
        &[
            "entry",
            "folder",
            "prompt",
            "title",
            "repeat",
            "at",
            "date",
            "weekdays",
            "time_zone",
            "enabled",
            "mode",
            "timeout_minutes",
        ],
    ),
    (
        "host",
        &[
            "agents",
            "providers",
            "extensions",
            "profiles",
            "accounts",
            "pools",
            "roles",
            "disabled",
            "services",
        ],
    ),
    ("settings", &["power"]),
    ("settings.power", &["keep_awake"]),
    ("permissions", &["protected", "approvers"]),
    (
        "permissions.approvers.NAME",
        &[
            "provider",
            "settings",
            "notifier",
            "detail",
            "timeout_seconds",
            "only_when_away",
        ],
    ),
    ("usage", &["limit_phrases", "warn_permille"]),
    ("notifications", &["notifiers"]),
    (
        "notifications.notifiers.NAME",
        &[
            "provider",
            "library",
            "source",
            "source_settings",
            "import_search",
            "settings",
        ],
    ),
    (
        "host.agents.NAME",
        &[
            "program",
            "args",
            "harness",
            "library",
            "source",
            "source_settings",
            "import_search",
            "settings",
            "account_settings",
            "executable",
            "setting_sources",
            "cache_lifetime",
            "login_dir",
            "shell",
            "profiles",
            "accounts",
            "usage",
            "usage_settings",
            "title",
            "shared",
            "environment",
            "shared_idle_seconds",
            "shared_permission_window_seconds",
            "shared_keep_log",
            "shared_log_entries",
            "shared_log_bytes",
            "listen",
            "transport",
            "transport_library",
            "transport_source",
            "transport_source_settings",
            "transport_import_search",
            "transport_settings",
            "working_roots",
            "worktrees",
            "peers",
            "max_peers",
        ],
    ),
    (
        "host.providers.NAME",
        &[
            "library",
            "source",
            "source_settings",
            "import_search",
            "settings",
            "provider",
            "max_sessions",
            "listen",
            "transport",
            "transport_library",
            "transport_source",
            "transport_source_settings",
            "transport_import_search",
            "transport_settings",
            "working_roots",
            "peers",
            "max_peers",
        ],
    ),
    (
        "host.accounts.NAME",
        &[
            "kind",
            "id",
            "settings",
            "route",
            "vault",
            "item",
            "uses_at_once",
            "session_copies",
        ],
    ),
    (
        "network",
        &[
            "route",
            "routes",
            "endpoints",
            "idle_seconds",
            "open_seconds",
            "max_leases",
            "prefer_webtransport",
            "connect_timeout",
            "send_sole_certificate",
            "failover",
            "bad_proxy_ttl",
        ],
    ),
    (
        "network.routes.NAME",
        &["provider", "settings", "share_with"],
    ),
    ("host", &["secrets"]),
    ("host.secrets.NAME", &["share_with"]),
    ("host.pools.NAME", &["standard", "accounts", "strategy"]),
    (
        "host.roles.NAME",
        &[
            "title",
            "strategy",
            "needs",
            "stick",
            "handover",
            "resume_prompt",
            "retry_task",
            "ends_with",
            "max_asks",
            "ask_minutes",
            "attach_bytes",
            "max_depth",
            "members",
        ],
    ),
    (
        "host.extensions.NAME",
        &[
            "library",
            "source",
            "source_settings",
            "import_search",
            "provider",
            "pin",
            "sha256",
            "root",
        ],
    ),
];

/// The keys the host reads that no page edits because the host or the Store writes them, with why.
#[cfg(test)]
pub(crate) const OWNED: &[(&str, &str, &str)] = &[
    (
        "(top level)",
        "policy",
        "written in the configuration file: the name of the policy in force, which no page offers yet",
    ),
    (
        "(top level)",
        "policies",
        "written in the configuration file: each policy is rules by the key of a setting a policy can name, which no page offers yet",
    ),
    (
        "(top level)",
        "ext",
        "each extension's own table, whose keys the extension names and the host passes on whole: no generic page can list them",
    ),
    (
        "host",
        "account_providers",
        "written in the configuration file: the settings a deployment declares for an account provider, whose keys the provider names, which no page offers yet",
    ),
    (
        "host.account_providers.NAME",
        "settings",
        "written in the configuration file: its keys are the provider's own, which no page offers yet",
    ),
    (
        "host",
        "env",
        "written in the configuration file: a variable's one of six forms (value, from_env, from_file, remove, prepend, append), which no page offers yet",
    ),
    (
        "host",
        "service_providers",
        "written in the configuration file: which provider answers a host service name two extensions declare, which no page offers yet",
    ),
    (
        "host",
        "network",
        "the table moved to [network]: the host refuses one that is still here, naming it, so no setting is dropped unseen",
    ),
    (
        "host",
        "allow_extensions",
        "the Store's overlay page writes the digest of an overlay's package when the person presses Allow",
    ),
    (
        "host",
        "overlay_python",
        "written in the configuration file: the Python source that runs an overlay's Python packages, which no page offers yet",
    ),
    (
        "host.extensions.NAME",
        "pin",
        "the Store writes the pin when it installs the extension",
    ),
    (
        "host.extensions.NAME",
        "root",
        "the Store writes the folder the pin covers",
    ),
    (
        "host.extensions.NAME",
        "sha256",
        "the Store writes the library's digest",
    ),
    (
        "host.accounts.NAME",
        "id",
        "the host makes the id of an account and its stored credential is kept under it",
    ),
];

/// A key as the person reads it: `max_per_repository` is "Max per repository".
fn title_of(key: &str) -> String {
    let mut text = key.replace('_', " ");
    if let Some(first) = text.get_mut(..1) {
        first.make_ascii_uppercase();
    }
    text
}

fn table_title(table: &Table) -> String {
    format!("[{}]", table.path.join("."))
}

/// The guatiao schema of one entry of `table`: one member per key, in the order [`TABLES`] gives them.
fn schema_of(table: &Table) -> crate::forms::Doc {
    use coqui_acp_api::guatiao::schema::{FieldBuilder, KindBuilder, SchemaBuilder};
    let mut schema = SchemaBuilder::new().title(&table_title(table));
    for (key, kind) in table.fields {
        let shown = match kind {
            Kind::Bool => KindBuilder::bool(),
            Kind::Int => KindBuilder::int_bounds(Some(0), None),
            Kind::Number => KindBuilder::float_bounds(Some(0.0), None),
            Kind::Text | Kind::Json => KindBuilder::string(),
            Kind::Lines => KindBuilder::list(KindBuilder::string()),
        };
        let mut field = FieldBuilder::new(key, shown).title(&title_of(key));
        if *kind == Kind::Json {
            field = field.option("x-json", true);
        }
        schema = schema.field(field);
    }
    schema
        .finish()
        .ok()
        .map(crate::forms::Doc::new)
        .unwrap_or_default()
}

/// Whether `value` is something a setting of `kind` holds.
fn fits(kind: Kind, value: &Value) -> bool {
    match kind {
        Kind::Bool => value.is_boolean(),
        Kind::Int => value.is_i64() || value.is_u64(),
        Kind::Number => value.is_number(),
        Kind::Text => value.is_string(),
        Kind::Lines => value
            .as_array()
            .is_some_and(|items| items.iter().all(Value::is_string)),
        Kind::Json => value.is_object() || value.is_array(),
    }
}

impl Table {
    /// The table `path` is, or the entry of one: `path` is a table's whole path, or for a table of entries its path and a name.
    fn named(path: &[String]) -> Option<(&'static Table, Option<String>)> {
        TABLES.iter().find_map(|table| {
            let same = |len: usize| {
                path.len() == len
                    && table
                        .path
                        .iter()
                        .zip(path)
                        .all(|(want, have)| *want == have)
            };
            match table.shape {
                Shape::Entries | Shape::Pairs if same(table.path.len() + 1) => {
                    Some((table, path.last().cloned()))
                }
                Shape::Flat | Shape::List if same(table.path.len()) => Some((table, None)),
                _ => None,
            }
        })
    }

    fn check(&self, value: &Value) -> Result<(), String> {
        let check_entry = |entry: &Value| -> Result<(), String> {
            let Value::Object(map) = entry else {
                return Err(format!("{} holds tables", table_title(self)));
            };
            for (key, held) in map {
                let Some((_, kind)) = self.fields.iter().find(|(name, _)| name == key) else {
                    return Err(format!("{} has no setting {key}", table_title(self)));
                };
                if !fits(*kind, held) {
                    return Err(format!(
                        "{key} in {} is not what that setting holds",
                        table_title(self)
                    ));
                }
            }
            Ok(())
        };
        match (self.shape, value) {
            (Shape::Pairs, Value::String(_)) => Ok(()),
            (Shape::Pairs, _) => Err(format!("{} holds text", table_title(self))),
            (Shape::List, Value::Array(rows)) => rows.iter().try_for_each(check_entry),
            (Shape::List, _) => Err(format!("{} is a list of tables", table_title(self))),
            (_, entry) => check_entry(entry),
        }
    }
}

fn lookup<'a>(root: &'a Value, path: &[&str]) -> Option<&'a Value> {
    path.iter().try_fold(root, |here, key| here.get(key))
}

impl Files {
    /// `config/layers`: every layer of the configuration, lowest first, each with the document it holds, which one is written, and the
    /// store's revision. What an application that shows where a value comes from reads, whether or not a host serves it.
    pub(crate) fn config_layers(&self) -> Outcome {
        let store = self.store()?;
        let info = store.describe().map_err(store_failed)?;
        let snapshot = store.read(&crate::reach::host()).map_err(store_failed)?;
        let layers: Vec<LayerRow> = info
            .layers
            .iter()
            .map(|layer| {
                let document = snapshot
                    .layers
                    .iter()
                    .find(|read| read.id == layer.id)
                    .and_then(|read| json_of(&read.document))
                    .unwrap_or_else(|| json!({}));
                LayerRow {
                    id: layer.id.clone(),
                    label: layer.label.clone(),
                    origin: layer.origin.clone(),
                    writable: layer.writable,
                    role: layer.role.as_str(),
                    extension: layer.extension.clone(),
                    document,
                }
            })
            .collect();
        Ok(reply(&Layers {
            name: info.name,
            base_dir: info.base_dir,
            revision: snapshot.revision,
            layers,
        }))
    }

    /// `config/change` `{ops: [{path, value?}], check?, revision?}`: makes the ops in the person's own layer, all or none, through the
    /// configuration store: a `value` sets the path, none takes it out. With `check` nothing is written; a `revision` the store has left
    /// is refused with `-32004`.
    pub(crate) fn config_change(&self, params: &Value) -> Outcome {
        let _one = self
            .writing
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let store = self.store()?;
        let ChangeParams {
            ops,
            check,
            revision,
        } = read("config/change", params)?;
        let ops: Vec<Op> = ops
            .into_iter()
            .map(|op| {
                if op.path.is_empty() {
                    return Err(bad("path is the keys from the top, as a list of text"));
                }
                let path = op.path;
                let given: Option<Value> = op
                    .value
                    .as_ref()
                    .and_then(json_of)
                    .filter(|value| !value.is_null());
                // The rules the person made are `[permissions.rules]`, which only `rules/write` changes.
                let given = if path == ["permissions"] {
                    self.with_held_rules(given.as_ref().unwrap_or(&Value::Null))?
                } else {
                    given
                };
                Ok(match given {
                    Some(value) => Op::set(path.iter().map(String::as_str), value_of(&value)),
                    None => Op::remove(path.iter().map(String::as_str)),
                })
            })
            .collect::<Result<_, (i32, String)>>()?;
        let mut changes = Changes::of(ops);
        changes.check_only = check == Some(true);
        changes.expect_revision = revision;
        let done = store
            .change(changes, &crate::reach::host())
            .map_err(|error| {
                let status = error.to_string();
                (
                    if status.contains("changed since") {
                        super::CHANGED
                    } else {
                        super::REFUSED
                    },
                    status,
                )
            })?;
        Ok(reply(&Changed {
            revision: done.revision,
            restart: true,
        }))
    }

    /// `config/advanced`: every table the generic editor offers, with its schema, what the person's own file holds and what a lower layer
    /// gives (`inherited`, each with the label of the layer it comes from).
    pub(crate) fn advanced_list(&self) -> Outcome {
        let store = self.store()?;
        let info = store.describe().map_err(store_failed)?;
        let own = info.writable().unwrap_or_default().to_owned();
        let snapshot = store.read(&crate::reach::host()).map_err(store_failed)?;
        let layer_label = |id: &str| {
            info.layers
                .iter()
                .find(|layer| layer.id == id)
                .map_or_else(|| id.to_owned(), |layer| layer.label.clone())
        };
        let documents: Vec<(String, Value)> = snapshot
            .layers
            .iter()
            .map(|layer| {
                (
                    layer.id.clone(),
                    json_of(&layer.document).unwrap_or_else(|| json!({})),
                )
            })
            .collect();
        let mut tables = Vec::new();
        for table in TABLES {
            let mut mine = Value::Null;
            let mut inherited = indexmap::IndexMap::new();
            for (id, document) in &documents {
                let Some(held) = lookup(document, table.path) else {
                    continue;
                };
                if *id == own {
                    mine = held.clone();
                    continue;
                }
                let from = layer_label(id);
                match (table.shape, held) {
                    (Shape::Entries | Shape::Pairs, Value::Object(entries)) => {
                        for (name, entry) in entries {
                            inherited.insert(
                                name.clone(),
                                Inherited {
                                    layer: from.clone(),
                                    value: entry.clone(),
                                },
                            );
                        }
                    }
                    (Shape::Flat, Value::Object(keys)) => {
                        for (key, value) in keys {
                            inherited.insert(
                                key.clone(),
                                Inherited {
                                    layer: from.clone(),
                                    value: value.clone(),
                                },
                            );
                        }
                    }
                    (_, whole) => {
                        inherited.insert(
                            String::new(),
                            Inherited {
                                layer: from.clone(),
                                value: whole.clone(),
                            },
                        );
                    }
                }
            }
            // What the person's own layer names takes the place of what a lower layer gave for the same entry.
            if let (Shape::Entries | Shape::Pairs | Shape::Flat, Value::Object(own_keys)) =
                (table.shape, &mine)
            {
                inherited.retain(|key, _| !own_keys.contains_key(key));
            }
            tables.push(TableRow {
                path: table.path,
                title: table_title(table),
                shape: match table.shape {
                    Shape::Flat => "flat",
                    Shape::Entries => "entries",
                    Shape::List => "list",
                    Shape::Pairs => "pairs",
                },
                schema: schema_of(table),
                own: mine,
                inherited,
            });
        }
        Ok(reply(&Advanced {
            tables,
            revision: snapshot.revision,
            restart: true,
        }))
    }

    /// `config/advanced_set` `{path, value, check?, revision?}`: makes the table at `path` (or, for a table of entries, the entry) hold
    /// `value` in the person's own file, or takes it out when `value` is null. With `check` nothing is written and the answer is whether
    /// the host would read the result. A `revision` the file has left is refused.
    pub(crate) fn advanced_set(&self, params: &Value) -> Outcome {
        let _one = self
            .writing
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let store = self.store()?;
        let AdvancedSetParams {
            path,
            value,
            check,
            revision,
        } = read("config/advanced_set", params)?;
        if path.is_empty() {
            return Err(bad("path is the keys from the top, as a list of text"));
        }
        let Some((table, _)) = Table::named(&path) else {
            return Err((
                super::super::DENIED,
                format!(
                    "{} is not a table the generic editor offers",
                    path.join(".")
                ),
            ));
        };
        // The portal enforces what a person must not set, so it reads `[portal]` from the system's canoa.cfg alone, which this page
        // does not write: it shows what is there, and `canoa portal config set` changes it.
        if path.first().map(String::as_str) == Some("portal") {
            return Err(refused(&format!(
                "the portal reads [portal] from the system's {} only: change it with `{} portal config set KEY VALUE`, as an account that may write that file",
                canoa::brand::CONFIG_FILE,
                canoa::brand::PROGRAM
            )));
        }
        let value = value.as_ref().and_then(json_of).unwrap_or(Value::Null);
        let value = &value;
        let keys: Vec<&str> = path.iter().map(String::as_str).collect();
        let ops = if value.is_null() && !(table.shape == Shape::Flat && keys == ["host"]) {
            vec![Op::remove(keys)]
        } else {
            let value = if value.is_null() { &json!({}) } else { value };
            table.check(value).map_err(|why| refused(&why))?;
            match (table.shape, value) {
                // A table of settings is written key by key, so what its table holds besides the settings it names (the agents under
                // `[host]`) stays, and a setting left out of `value` is taken out.
                (Shape::Flat, Value::Object(given)) => {
                    let mine = serde_json::to_value(self.own_tables()?).unwrap_or(Value::Null);
                    table
                        .fields
                        .iter()
                        .filter_map(|(key, _)| {
                            let mut at = keys.clone();
                            at.push(key);
                            match given.get(*key) {
                                Some(held) => Some(Op::set(at, value_of(held))),
                                // What a lower layer gives is not the person's file's to take out.
                                None if lookup(&mine, &at).is_some() => Some(Op::remove(at)),
                                None => None,
                            }
                        })
                        .collect()
                }
                _ => vec![Op::set(keys, value_of(value))],
            }
        };
        let mut changes = Changes::of(ops);
        changes.check_only = check == Some(true);
        changes.expect_revision = revision;
        let done = store
            .change(changes, &crate::reach::host())
            .map_err(|error| {
                let status = error.to_string();
                (
                    if status.contains("changed since") {
                        super::CHANGED
                    } else {
                        super::REFUSED
                    },
                    status,
                )
            })?;
        Ok(reply(&AdvancedChanged {
            path,
            revision: done.revision,
            restart: true,
        }))
    }
}
