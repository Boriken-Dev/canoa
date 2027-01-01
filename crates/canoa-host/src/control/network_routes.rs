//! Network routes on the control channel: `routes/list`, `routes/offers`, `routes/set`, `routes/remove`, `routes/default`,
//! `routes/test` and `accounts/set_route`. A route is a provider of the `network_route` kind and its settings, written as
//! `[network.routes.NAME]`; the host's own is `[network] route`, an account's is `[host.accounts.NAME] route`.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "the clock is std's"
)]

use std::time::Instant;

use std::collections::BTreeMap;

use canoa::config_store::{Changes, ConfigStore, Op, value_of};
use coqui_acp_api::guatiao::{FromValue, Value as Given};
use serde::Serialize;
use serde_json::{Value, json};

use super::params::{Refusal, read, reply};
use super::typed_wire::Settings;
use super::{BAD_PARAMS, NOT_FOUND, REFUSED};
use crate::config::{Config, DIRECT_ROUTE, RouteConfig, SYSTEM_ROUTE};
use crate::network::routes::catalog::LeftOut;
use crate::network::routes::{self, RouteCatalog};

/// Whether `name` is a route of `config`'s host.
/// A route a provider finds on this computer counts, since a reference may name it.
fn has(config: &Config, name: &str) -> bool {
    name == SYSTEM_ROUTE
        || name == DIRECT_ROUTE
        || config.network.routes.contains_key(name)
        || RouteCatalog::of(config)
            .discovered()
            .iter()
            .any(|found| found.id == name)
}

fn write(store: &dyn ConfigStore, ops: Vec<Op>) -> Result<(), Refusal> {
    store
        .change(Changes::of(ops), &crate::reach::host())
        .map(|_| ())
        .map_err(|error| (REFUSED, error.to_string()))
}

/// The profiles whose `network` item names the route `name`.
fn profiles_using(config: &Config, name: &str) -> Vec<String> {
    config
        .local_profiles
        .presets
        .iter()
        .filter(|(_, preset)| {
            preset
                .items
                .get("network")
                .and_then(|item| item.get("routes"))
                .and_then(Value::as_array)
                .is_some_and(|routes| {
                    routes
                        .iter()
                        .any(|each| each.get("route").and_then(Value::as_str) == Some(name))
                })
        })
        .map(|(profile, _)| profile.clone())
        .collect()
}

/// What `routes/remove` and `routes/default` take.
#[derive(FromValue, Debug)]
#[map(crate = ::coqui_acp_api::guatiao)]
struct NameParams {
    /// The route.
    name: String,
}

/// What `routes/set` takes.
#[derive(FromValue, Debug)]
#[map(crate = ::coqui_acp_api::guatiao)]
struct SetParams {
    /// The route to make or change.
    name: String,
    /// The provider of the `network_route` kind that serves it.
    provider: String,
    /// The provider's own settings, which it judges before anything is written.
    settings: Option<BTreeMap<String, Given>>,
    /// The scopes besides the ones that use the route whose providers may ask the host for it as an egress; absent keeps what the
    /// route has.
    share_with: Option<Vec<String>>,
}

/// What `accounts/set_route` takes.
#[derive(FromValue, Debug)]
#[map(crate = ::coqui_acp_api::guatiao)]
struct AccountRouteParams {
    /// The account.
    account: String,
    /// The route its own requests leave by; absent or null takes it back to the host's.
    route: Option<String>,
}

/// What `routes/test` takes.
#[derive(FromValue, Debug)]
#[map(crate = ::coqui_acp_api::guatiao)]
struct TestParams {
    /// The route to open.
    name: String,
    /// The address to reach through it; the first of `[network] endpoints` when absent or empty.
    url: Option<String>,
}

/// Where a route is used.
#[derive(Debug, Serialize)]
struct Uses {
    host: bool,
    accounts: Vec<String>,
    profiles: Vec<String>,
}

/// What a route that asks to be unlocked says of it: what is asked, and whether the connection that listed it has answered.
#[derive(Debug, Serialize)]
struct UnlockRow {
    /// What is asked, in words for the person.
    title: String,
    /// More on why.
    #[serde(skip_serializing_if = "Option::is_none")]
    detail: Option<String>,
    /// Whether the connection that asked for the list has unlocked it. The answer itself is never listed.
    unlocked: bool,
}

impl UnlockRow {
    fn of(
        info: &batey_net::route::RouteInfo,
        unlocked: &dyn Fn(&str) -> bool,
        name: &str,
    ) -> Option<Self> {
        info.unlock.as_ref().map(|asked| Self {
            title: asked.title.clone(),
            detail: asked.detail.clone(),
            unlocked: unlocked(name),
        })
    }
}

/// One route of `routes/list`.
#[derive(Debug, Serialize)]
struct RouteRow {
    name: String,
    /// What the instance is a provider of: always `network_route`.
    kind: &'static str,
    /// `configured` (canoa.cfg, or one of the two every host has), `discovered` (a provider found it on this computer) or
    /// `unresolved` (a reference no configuration layer and no discovery defines).
    origin: &'static str,
    /// What a discovered route can do, as its provider says; empty for the others.
    capabilities: Vec<String>,
    provider: String,
    title: Option<String>,
    /// Whether canoa.cfg makes it the host's route, from the host's next start.
    default: bool,
    /// Whether it is the route the running host leaves by.
    in_force: bool,
    builtin: bool,
    sharing: Option<String>,
    /// What it asks of the person before it opens, when it asks.
    #[serde(skip_serializing_if = "Option::is_none")]
    unlock: Option<UnlockRow>,
    settings: Option<Settings>,
    share_with: Vec<String>,
    uses: Uses,
    leases: usize,
    state: Option<String>,
    problems: Vec<String>,
}

/// `routes/list`.
#[derive(Debug, Serialize)]
pub(super) struct RouteList {
    routes: Vec<RouteRow>,
    /// The routes providers found that are not among `routes`, each with why.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    left_out: Vec<LeftOut>,
    default: String,
    /// The link this request came on, which a session names in `initialize` to reach the routes it unlocked.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) link: Option<u64>,
}

/// One provider of `routes/offers`: what a route is made from.
#[derive(Debug, Serialize)]
struct OfferRow {
    provider: String,
    origin: String,
    title: String,
    description: Option<String>,
    sharing: String,
    secrets: Vec<String>,
    /// The settings' JSON Schema and its form: the provider's own description of them, which a page draws.
    schema: Option<crate::forms::Doc>,
    form: Option<crate::forms::Form>,
}

/// `routes/offers`.
#[derive(Debug, Serialize)]
struct Offers {
    offers: Vec<OfferRow>,
}

/// The route `routes/set` made.
#[derive(Debug, Serialize)]
struct Made {
    name: String,
    provider: String,
}

/// `routes/set`.
#[derive(Debug, Serialize)]
struct SetAnswer {
    route: Made,
    restart: bool,
}

/// `routes/remove`.
#[derive(Debug, Serialize)]
struct Removed {
    removed: bool,
    restart: bool,
}

/// `routes/default`.
#[derive(Debug, Serialize)]
struct DefaultAnswer {
    default: String,
    restart: bool,
}

/// `accounts/set_route`.
#[derive(Debug, Serialize)]
struct AccountRouted {
    account: String,
    route: Option<String>,
    restart: bool,
}

/// `routes/test`: how the route reached the address, or why it did not.
#[derive(Debug, Serialize)]
struct Tried {
    ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    url: Option<String>,
    /// The proxies chosen, or `direct`.
    #[serde(skip_serializing_if = "Option::is_none")]
    via: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    direct: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    millis: Option<u64>,
    /// What went wrong, in words.
    #[serde(skip_serializing_if = "Option::is_none")]
    why: Option<String>,
    /// What kind of failure opening the route was.
    #[serde(skip_serializing_if = "Option::is_none")]
    kind: Option<String>,
}

/// Where each route is used.
fn uses_of(config: &Config, name: &str) -> Uses {
    Uses {
        host: config.network.default_route() == name,
        accounts: config
            .accounts
            .iter()
            .filter(|(_, account)| account.route.as_deref() == Some(name))
            .map(|(account, _)| account.clone())
            .collect(),
        profiles: profiles_using(config, name),
    }
}

/// `routes/list` `{}`: the routes of this host, `system` and `direct` first, each with its provider, whether it is the host's, where
/// it is used, how many leases are open and what is wrong with it; then the routes providers find on this computer (an entry of
/// `[network.routes]` of the same name wins), and the names that are referred to and defined nowhere. A discovered or unresolved row
/// carries no settings. A found route that is not listed is in `left_out`, with why.
pub(super) fn list(config: &Config) -> Value {
    reply(&list_with(config, &RouteCatalog::of(config), &|_| false))
}

/// [`list`] over `catalog`; `unlocked` says whether the connection that asked holds the unlock of a route that asks for one.
pub(super) fn list_with(
    config: &Config,
    catalog: &RouteCatalog,
    unlocked: &dyn Fn(&str) -> bool,
) -> RouteList {
    let providers = catalog.list();
    let in_force = routes::host_route_name();
    let mut rows: Vec<RouteRow> =
        routes::names(config)
            .into_iter()
            .map(|name| {
                let provider = config
                    .network
                    .routes
                    .get(&name)
                    .map_or(name.as_str(), |route| route.provider.as_str())
                    .to_owned();
                let listed = providers.iter().find(|each| each.id == provider);
                let standing = routes::standing(catalog, config, &name);
                RouteRow {
                    kind: "network_route",
                    origin: "configured",
                    capabilities: Vec::new(),
                    title: listed.map(|each| each.info.title.clone()),
                    default: config.network.default_route() == name,
                    in_force: in_force == name,
                    builtin: name == SYSTEM_ROUTE || name == DIRECT_ROUTE,
                    sharing: listed.map(|each| format!("{:?}", each.info.sharing)),
                    unlock: listed.and_then(|each| UnlockRow::of(&each.info, unlocked, &name)),
                    settings: config.network.routes.get(&name).map(|route| {
                        Settings(route.settings.as_object().cloned().unwrap_or_default())
                    }),
                    share_with: config
                        .network
                        .routes
                        .get(&name)
                        .map(|route| route.share_with.clone())
                        .unwrap_or_default(),
                    uses: uses_of(config, &name),
                    leases: standing.leases,
                    state: standing.status,
                    problems: standing.problems,
                    provider,
                    name,
                }
            })
            .collect();
    let (discovered, mut left_out) = catalog.found();
    for found in discovered {
        if rows.iter().any(|row| row.name == found.id) {
            left_out.push(LeftOut::new(
                Some(&found.id),
                &found.provider,
                "[network.routes] has a route of this name, which is the one used",
            ));
            continue;
        }
        let listed = providers.iter().find(|each| each.id == found.provider);
        rows.push(RouteRow {
            kind: "network_route",
            origin: "discovered",
            capabilities: found.capabilities,
            title: found
                .title
                .or_else(|| listed.map(|each| each.info.title.clone())),
            default: config.network.default_route() == found.id,
            in_force: in_force == found.id,
            builtin: false,
            sharing: listed.map(|each| format!("{:?}", each.info.sharing)),
            unlock: listed.and_then(|each| UnlockRow::of(&each.info, unlocked, &found.id)),
            settings: None,
            share_with: Vec::new(),
            uses: uses_of(config, &found.id),
            leases: 0,
            state: None,
            problems: Vec::new(),
            provider: found.provider,
            name: found.id,
        });
    }
    for name in referred_to(config) {
        if rows.iter().any(|row| row.name == name) {
            continue;
        }
        rows.push(RouteRow {
            kind: "network_route",
            origin: "unresolved",
            capabilities: Vec::new(),
            title: None,
            default: config.network.default_route() == name,
            in_force: in_force == name,
            builtin: false,
            sharing: None,
            unlock: None,
            settings: None,
            share_with: Vec::new(),
            uses: uses_of(config, &name),
            leases: 0,
            state: None,
            problems: vec![
                "it is named, and no configuration layer and no discovery defines it".to_owned(),
            ],
            provider: String::new(),
            name,
        });
    }
    // The host's own route, while it does not open, says here what the host says to what needs it.
    if let Some(refused) = routes::host_refused()
        && let Some(row) = rows.iter_mut().find(|row| row.name == refused.route)
    {
        row.state = Some(refused.to_string());
        row.problems.push(refused.to_string());
    }
    RouteList {
        routes: rows,
        left_out,
        default: config.network.default_route().to_owned(),
        link: None,
    }
}

/// The route names the host's default and the accounts refer to.
fn referred_to(config: &Config) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    names.push(config.network.default_route().to_owned());
    names.extend(
        config
            .accounts
            .values()
            .filter_map(|account| account.route.clone()),
    );
    names.dedup();
    names
}

/// `routes/offers` `{}`: the providers of the kind, each with its schema and form, from which a route is made.
pub(super) fn offers(config: &Config) -> Value {
    let offers = RouteCatalog::of(config)
        .list()
        .into_iter()
        .map(|each| OfferRow {
            provider: each.id,
            origin: each.origin,
            title: each.info.title.clone(),
            description: each.info.description.clone(),
            sharing: format!("{:?}", each.info.sharing),
            secrets: each.info.secrets.clone(),
            schema: each.schema,
            form: each.form,
        })
        .collect();
    reply(&Offers { offers })
}

/// A route's table as canoa.cfg holds it: the provider, its settings, and the scopes it is shared with (left out when none).
#[derive(Serialize)]
struct RouteTable<'a> {
    provider: &'a str,
    settings: &'a Value,
    #[serde(skip_serializing_if = "<[String]>::is_empty")]
    share_with: &'a [String],
}

/// Whether `params` of `routes/set` would change a route that names a saved secret, shown names aside.
// typed-boundary: free-form the route's settings are its provider's
pub(super) fn check_named(config: &Config, params: &Value) -> Result<(), Refusal> {
    let held = params["name"]
        .as_str()
        .and_then(|name| config.network.routes.get(name));
    let before = held.map_or(Value::Null, |route| {
        json!({"provider": route.provider, "settings": route.settings, "share_with": route.share_with})
    });
    let mut after = json!({"provider": params["provider"], "settings": params["settings"]});
    after["share_with"] = match params.get("share_with").filter(|given| !given.is_null()) {
        Some(given) => given.clone(),
        None => before["share_with"].clone(),
    };
    canoa::destination::check_named(&before, &after).map_err(|why| (REFUSED, why.wire()))
}

/// `routes/set` `{"name", "provider", "settings"?}`: makes the route `name`, or changes it. The provider judges the settings first, and
/// a route it finds wrong is refused with its words. A running host takes the change at the route's next use, but its own
/// route is the one it started with.
pub(super) fn set(
    store: &dyn ConfigStore,
    config: &Config,
    params: &Value,
) -> Result<Value, Refusal> {
    let SetParams {
        name,
        provider,
        settings,
        share_with,
    } = read("routes/set", params)?;
    let (name, provider) = (name.as_str(), provider.as_str());
    if let Some(why) = canoa::config_store::id_problem(name) {
        return Err((BAD_PARAMS, why));
    }
    if name == SYSTEM_ROUTE || name == DIRECT_ROUTE {
        return Err((
            REFUSED,
            format!(
                "{name} is a route every host has: it needs no table, and its name is not given to another"
            ),
        ));
    }
    let settings = Value::Object(Settings::given(settings.as_ref())?.0);
    let catalog = RouteCatalog::of(config);
    let problems = routes::problems_of(&catalog, config, provider, &settings);
    if !problems.is_empty() {
        return Err((REFUSED, problems.join("; ")));
    }
    let share_with = share_with.unwrap_or_else(|| {
        config
            .network
            .routes
            .get(name)
            .map(|route| route.share_with.clone())
            .unwrap_or_default()
    });
    if let Some(bad) = share_with
        .iter()
        .find(|scope| !RouteConfig::scope_ok(scope))
    {
        return Err((
            BAD_PARAMS,
            format!(
                "share_with names {bad}, which is none of host, account:NAME, account:*, session:ID, session:* or *"
            ),
        ));
    }
    let body = serde_json::to_value(RouteTable {
        provider,
        settings: &settings,
        share_with: &share_with,
    })
    .map_err(|error| (REFUSED, error.to_string()))?;
    write(
        store,
        vec![Op::set(["network", "routes", name], value_of(&body))],
    )?;
    let in_force = routes::host_route_name();
    Ok(reply(&SetAnswer {
        route: Made {
            name: name.to_owned(),
            provider: provider.to_owned(),
        },
        // A host still trying to open its route takes what is saved for it at once.
        restart: if name == in_force {
            routes::host_refused().is_none()
        } else {
            name == config.network.default_route()
        },
    }))
}

/// `routes/remove` `{"name"}`: refused while it is the host's route or an account or profile names it, saying where.
pub(super) fn remove(
    store: &dyn ConfigStore,
    config: &Config,
    params: &Value,
) -> Result<Value, Refusal> {
    let NameParams { name } = read("routes/remove", params)?;
    let name = name.as_str();
    if name == SYSTEM_ROUTE || name == DIRECT_ROUTE {
        return Err((REFUSED, format!("{name} is a route every host has")));
    }
    if !config.network.routes.contains_key(name) {
        return Err((NOT_FOUND, format!("no route called {name}")));
    }
    let uses = uses_of(config, name);
    if uses.host {
        return Err((
            REFUSED,
            format!("{name} is the host's route: make another the default first"),
        ));
    }
    if let Some(account) = uses.accounts.first() {
        return Err((REFUSED, format!("the account {account} uses {name}")));
    }
    if let Some(profile) = uses.profiles.first() {
        return Err((REFUSED, format!("the profile {profile} uses {name}")));
    }
    write(store, vec![Op::remove(["network", "routes", name])])?;
    Ok(reply(&Removed {
        removed: true,
        restart: false,
    }))
}

/// `routes/default` `{"name"}`: the route the host's own traffic leaves by.
pub(super) fn make_default(
    store: &dyn ConfigStore,
    config: &Config,
    params: &Value,
) -> Result<Value, Refusal> {
    let NameParams { name } = read("routes/default", params)?;
    if !has(config, &name) {
        return Err((NOT_FOUND, format!("no route called {name}")));
    }
    write(
        store,
        vec![Op::set(["network", "route"], value_of(&json!(name)))],
    )?;
    Ok(reply(&DefaultAnswer {
        default: name,
        restart: true,
    }))
}

/// `accounts/set_route` `{"account", "route"?}`: the route the account's own requests leave by; absent or null takes it back to the
/// host's.
pub(super) fn set_account_route(
    store: &dyn ConfigStore,
    config: &Config,
    params: &Value,
) -> Result<Value, Refusal> {
    let AccountRouteParams { account, route } = read("accounts/set_route", params)?;
    if !config.accounts.contains_key(&account) {
        return Err((NOT_FOUND, format!("no account called {account}")));
    }
    let key = ["host", "accounts", account.as_str(), "route"];
    match &route {
        None => write(store, vec![Op::remove(key)])?,
        Some(route) => {
            if !has(config, route) {
                return Err((NOT_FOUND, format!("no route called {route}")));
            }
            write(store, vec![Op::set(key, value_of(&json!(route)))])?;
        }
    }
    Ok(reply(&AccountRouted {
        account,
        route,
        restart: false,
    }))
}

/// `routes/test` `{"name", "url"?}`: opens the route and says how it would reach `url` (the first of `[network] endpoints` when
/// absent): the proxy chosen, the time, and the failure in words.
pub(super) fn test(config: &Config, params: &Value) -> Result<Value, Refusal> {
    test_over(config, params, &routes::opener(config))
}

/// [`test`] with the network of the route `name` opened by `open`, which a connection that unlocked the route supplies its own lease
/// to.
// typed-boundary: free-form the control channel's reply, written from a derived struct by `reply`; the params are read through `read`
pub(super) fn test_over(
    config: &Config,
    params: &Value,
    open: &dyn Fn(
        &str,
    ) -> Result<std::sync::Arc<batey_net::network::Network>, routes::RouteFailure>,
) -> Result<Value, Refusal> {
    let TestParams { name, url } = read("routes/test", params)?;
    let name = name.as_str();
    if !has(config, name) {
        return Err((NOT_FOUND, format!("no route called {name}")));
    }
    let url = match url {
        Some(url) if !url.is_empty() => url,
        _ => config.network.endpoints.first().cloned().ok_or((
            BAD_PARAMS,
            "url names an address to try: the host has no `endpoints` to default to".to_owned(),
        ))?,
    };
    let started = Instant::now();
    // The host's own route is not said to work while the host refuses what needs it.
    let opened = match routes::host_refused().filter(|refused| refused.route == name) {
        Some(refused) => Err(refused),
        None => open(name),
    };
    let network = match opened {
        Ok(network) => network,
        Err(failure) => {
            return Ok(reply(&Tried {
                ok: false,
                url: None,
                via: None,
                direct: None,
                millis: None,
                why: Some(failure.to_string()),
                kind: Some(format!("{:?}", failure.kind)),
            }));
        }
    };
    let chosen = network.resolver().lookup(&url);
    let millis = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
    Ok(reply(&match chosen {
        Ok(found) => Tried {
            ok: true,
            via: Some(
                found
                    .iter()
                    .map(|route| match route {
                        batey_net::network::ProxyRoute::Proxy(proxy) => proxy.to_string(),
                        _ => "direct".to_owned(),
                    })
                    .collect(),
            ),
            direct: Some(network.goes_direct(&url)),
            millis: Some(millis),
            url: Some(url),
            why: None,
            kind: None,
        },
        Err(error) => Tried {
            ok: false,
            url: Some(url),
            via: None,
            direct: None,
            millis: Some(millis),
            why: Some(error.to_string()),
            kind: None,
        },
    }))
}
