//! The portal's settings: the `[portal]` table of canoa.cfg's system layer, every key with a default.

use core::net::{IpAddr, SocketAddr};
use core::time::Duration;
use std::path::PathBuf;

use serde::Deserialize;

/// One authenticator of the sign-in list: a coqui-access provider and the configuration it is built from.
#[derive(Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Entry {
    /// The provider's id: `coqui_access_system` is built in; any other comes from `library`.
    pub provider: String,
    /// The Guatiao library that provides it, for a provider that is not built in.
    pub library: Option<PathBuf>,
    /// What the provider is configured with, checked against its own schema when the portal starts.
    pub config: serde_json::Map<String, serde_json::Value>,
    /// `enrol`: this provider keeps the certificates people pin to their accounts, through its account kind. Only a provider that
    /// takes a certificate and trusts pinned ones (`trust` of `pinned` or `pinned-or-ca`) can; at most one entry says so.
    pub enrol: bool,
}

impl Entry {
    /// An entry for `provider` with its default configuration.
    #[must_use]
    pub fn new(provider: impl Into<String>) -> Self {
        Self {
            provider: provider.into(),
            library: None,
            config: serde_json::Map::new(),
            enrol: false,
        }
    }
}

impl core::fmt::Debug for Entry {
    /// The keys of the configuration and never a value: a provider's settings can hold a bind password.
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Entry")
            .field("provider", &self.provider)
            .field("library", &self.library)
            .field("config", &self.config.keys().collect::<Vec<_>>())
            .field("enrol", &self.enrol)
            .finish()
    }
}

/// One rule of the matcher that ties a certificate's claims to an account: a template over the claims, and what its rendering
/// is in the directory (`by` is `name`, `email`, `id` or `filter`). The words are coqui-access's `MatchRule`.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct MatcherRule {
    /// What the rendered text is: `name`, `email`, `id` or `filter`.
    pub by: String,
    /// The template, such as `{san.upn|local}`.
    pub template: String,
    /// The realm `local` strips; a rule that uses `local` names this or `pins`.
    pub domain: Option<String>,
    /// The name of a pin source the account must hold the certificate in. The portal gives none yet.
    pub pins: Option<String>,
}

impl MatcherRule {
    /// A rule: `by`, `template` and the realm it strips, if it does.
    #[must_use]
    pub fn new(by: &str, template: &str, domain: Option<&str>) -> Self {
        Self {
            by: by.to_owned(),
            template: template.to_owned(),
            domain: domain.map(str::to_owned),
            pins: None,
        }
    }
}

/// Where the portal keeps its ledger of people when `[instances.identity] ledger` does not say, and a controller needs one.
pub const DEFAULT_LEDGER: &str = "/var/lib/canoa-portal/people.jsonl";

/// Where a person's key comes from (`[instances.identity] source`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum IdSource {
    /// The id the sign-in gave (`uid:N`): a person keeps their slot when they are renamed.
    #[default]
    SignIn,
    /// The portal's own: the key is the name (`name:NAME`), whatever id the sign-in gave.
    Generated,
}

/// What the portal does when a controller cannot give each person ids of their own (`[instances] map`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MapMode {
    /// Ask for a slice of the range for each person, and let the controller refuse the start when it cannot map it.
    #[default]
    Required,
    /// Ask only when the controller says it can, and say in the log when it cannot.
    WhenPossible,
    /// Ask for none.
    Never,
}

/// What the person's identity has inside a container (`[instances] rights`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum RightsMode {
    /// Their name on user id 0, with no `sudo`.
    #[default]
    RootAlias,
    /// An ordinary user with `sudo` and no password.
    Sudo,
}

/// Where a person's files live (`[instances] storage`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StorageMode {
    /// A volume that outlives the instance.
    #[default]
    Persistent,
    /// What the instance has while it exists.
    Instance,
}

/// `[instances.identity]`: who a person is to the controller, and the ids outside a container that are theirs.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct IdentitySettings {
    /// `source`: `sign-in` (default) or `generated`.
    pub source: IdSource,
    /// `ledger`: the file of people. Unset: none for a controller that reaches hosts over sockets (the person's own account is
    /// their identity), `DEFAULT_LEDGER` for any other.
    pub ledger: Option<PathBuf>,
    /// `outer_base`: the first id outside that the portal gives people.
    pub outer_base: u64,
    /// `map_size`: how many ids each person has.
    pub map_size: u32,
    /// `people`: how many people the range has room for. `outer_base + people * map_size` stays below 4294967295.
    pub people: u32,
}

impl Default for IdentitySettings {
    fn default() -> Self {
        Self {
            source: IdSource::SignIn,
            ledger: None,
            outer_base: 2_200_000_000,
            map_size: 65_536,
            people: 10_000,
        }
    }
}

impl IdentitySettings {
    /// The ids outside these settings give the people.
    #[must_use]
    pub fn range(&self) -> super::ledger::Range {
        super::ledger::Range {
            base: self.outer_base,
            size: self.map_size,
            people: self.people,
        }
    }
}

/// `[instances]`: the provider of the `instance_controller` kind that starts and stops each person's host, and its own settings.
/// `system` is built in; any other comes from `library`, which the portal loads under the rules of an authenticator's.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct InstanceSettings {
    /// `controller`: the provider's id; `system` runs each host as the person's account through systemd.
    pub controller: String,
    /// `library`: the Guatiao library that provides a controller that is not built in.
    pub library: Option<PathBuf>,
    /// `settings`: the provider's own keys, checked against its schema when the portal binds.
    pub settings: serde_json::Map<String, serde_json::Value>,
    /// `identity`: the people's keys, slots and ids.
    pub identity: IdentitySettings,
    /// `map`: what to do when a controller cannot give each person ids of their own.
    pub map: MapMode,
    /// `rights`: what a person has inside a container.
    pub rights: RightsMode,
    /// `storage`: where a person's files live.
    pub storage: StorageMode,
    /// `storage_bytes`: how much room the storage has, where it has a size. Unset: the controller's own.
    pub storage_bytes: Option<u64>,
    /// `cpu_millis`: processor time an instance may use, in thousandths of a processor.
    pub cpu_millis: u32,
    /// `memory_bytes`: memory an instance may use.
    pub memory_bytes: u64,
    /// `pids`: processes and threads an instance may have.
    pub pids: u32,
}

impl Default for InstanceSettings {
    fn default() -> Self {
        Self {
            controller: "system".to_owned(),
            library: None,
            settings: serde_json::Map::new(),
            identity: IdentitySettings::default(),
            map: MapMode::default(),
            rights: RightsMode::default(),
            storage: StorageMode::default(),
            storage_bytes: None,
            cpu_millis: 2000,
            memory_bytes: 2 * 1024 * 1024 * 1024,
            pids: 512,
        }
    }
}

/// How the portal runs. `Settings::default()` is what runs with no file; each field is the file's key of the same name
/// (a duration as `NAME_seconds`).
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Settings {
    /// `socket`: the Unix socket a proxy reaches the portal at. Only a connection on it is believed when it says, in
    /// `client_address_header`, who the browser is. Its folder must be reachable by this service's account and the proxy's
    /// group alone.
    pub socket: Option<PathBuf>,
    /// `socket_group`: the group that may connect to `socket` (the proxy's), a name or a number; the portal's account must be
    /// in it.
    pub socket_group: Option<String>,
    /// `listen`: a loopback TCP address, for development. Any local user can connect to it or bind it first, so what is
    /// sent there is never believed about the browser's address and passwords should not cross it.
    pub listen: Option<SocketAddr>,
    /// `site`: the web app's build, the files a signed-in browser is given. Required.
    pub site: Option<PathBuf>,
    /// `brand`: a `brand.json` (`name`, `icon`, `accent`, `accent_on_dark`; the icon is an SVG, its path relative to this file) whose
    /// name and mark the portal's pages carry; `accent` and `accent_on_dark` colour the mark. Unset: the build's own brand.
    pub brand: Option<PathBuf>,
    /// `base_path`: the path the proxy serves the portal under, `/` or such as `/canoa/` (a leading and a trailing slash are added;
    /// words of letters, digits and `-`). The proxy passes the path on as it came, and a request outside it is answered `404`.
    pub base_path: String,
    /// `adjust_contrast`: move the accent of the pages' buttons and links, and the text of their notices, until each holds a
    /// contrast of 4.5 where it is read (the default). Off, the colours of the app's default look are used as given.
    pub adjust_contrast: bool,
    /// `[instances]`: what starts and stops each person's host.
    pub instances: InstanceSettings,
    /// `pam_service`: the PAM service that checks a password.
    pub pam_service: String,
    /// `min_uid`: the lowest user id that may sign in. Root never may.
    pub min_uid: u32,
    /// `groups`: the groups an account must be in. Name them: with none, every account on the machine that has a password may
    /// ask for a host.
    pub groups: Vec<String>,
    /// `authenticators`: the providers that sign people in, in order; each credential goes to the ones that take it, and a
    /// provider's `Unknown` passes it on while its `Invalid` ends the try. Default: the operating system's accounts alone.
    pub authenticators: Vec<Entry>,
    /// `sign_in_policy`: the provider that decides which methods a connection may use, from where it is made; `provider`
    /// defaults to the rules provider `coqui_signin_rules`, which is built in, and any other comes from `library`. With none,
    /// each configured method is enough alone, from anywhere.
    pub sign_in_policy: Option<Entry>,
    /// `matcher`: the rules that tie the claims of a certificate to an account, for a provider that names none itself (it answers
    /// by `claims`). `None` is coqui-access's defaults: the UPN as a name, then the email address as an email; `Some(vec![])`
    /// matches nobody. A rule that strips the realm (`local`) names its `domain`.
    pub matcher: Option<Vec<MatcherRule>>,
    /// `certificate_header`: the header the proxy puts a client certificate in, as base64 DER, leaf first, comma-separated. It
    /// is read only on `socket`, and the proxy must delete any of that name the browser sent.
    pub certificate_header: String,
    /// `libraries_any_owner`: load a provider's `library` whoever owns it and whoever may write it. By default the file and every
    /// directory above it must be owned by root and writable by no group or other, since the portal runs the library's code.
    pub libraries_any_owner: bool,
    /// `enrol_seconds`: how long after a password sign-in a session may pin a certificate. A session opened any other way never
    /// may. It is also how long a person has, once they have shown the factors the policy's `enrol` rule asks for, to set up a
    /// one-time code.
    pub enrol: Duration,
    /// `pending_seconds`: how long a sign-in that has passed a step waits for the next one.
    pub pending: Duration,
    /// `max_pending_tries`: the tries a pending sign-in allows at its next steps, right or wrong, before it ends and the person
    /// starts again.
    pub max_pending_tries: usize,
    /// `max_factor_failures_per_person`: failed tries at a second step for one account, from any address, in the window, after
    /// which its further tries are refused until failures leave the window.
    pub max_factor_failures_per_person: usize,
    /// `max_factor_failures_per_day`: failed second-step tries for one account, from any address, in `factor_day_seconds`
    /// (a day), which a guesser keeping under the window's limit is stopped by.
    pub max_factor_failures_per_day: usize,
    /// `factor_day_seconds`: the span `max_factor_failures_per_day` counts in.
    pub factor_day: Duration,
    /// `hosts`: names a request may carry in `Host`, besides `localhost` and addresses; an `Origin` must match `Host`.
    pub hosts: Vec<String>,
    /// `trusted_proxies`: addresses in `client_address_header` that are proxies of ours and so not the browser's.
    pub trusted_proxies: Vec<IpAddr>,
    /// `client_address_header`: the header the proxy puts the browser's address in; on `socket`, the last address in it that
    /// is not a trusted proxy is the browser's.
    pub client_address_header: String,
    /// `session_seconds`: how long a sign-in lasts.
    pub session: Duration,
    /// `idle_seconds`: how long a host nobody uses runs on.
    pub idle: Duration,
    /// `start_seconds`: how long a started host has to answer.
    pub start: Duration,
    /// `pair_seconds`: how long an introduced key is waited for.
    pub pair: Duration,
    /// `max_failures_per_pair`: failed sign-ins one address may make for one account in the window. Keep it, with the others,
    /// below the directory's own lockout threshold: they are the directory's only protection from a guessing browser.
    pub max_failures_per_pair: usize,
    /// `max_failures_per_address`: failed sign-ins one address (an IPv6 one by its /64) may make for any accounts.
    pub max_failures_per_address: usize,
    /// `slow_after_user_failures`: failures for one account, from anywhere, after which each further try waits.
    pub slow_after_user_failures: usize,
    /// `slow_seconds`: how long each failure past that adds to a try's wait, up to thirty times it.
    pub slow: Duration,
    /// `failure_window_seconds`: the window.
    pub failure_window: Duration,
    /// `failure_floor_seconds`: a failed sign-in is answered no sooner than this after its request began, whatever it failed
    /// for, so its time says nothing of whether the account exists.
    pub failure_floor: Duration,
    /// `max_connections`: browsers served at once.
    pub max_connections: usize,
    /// `max_sign_ins`: password checks under way at once.
    pub max_sign_ins: usize,
    /// `max_sessions`: sign-ins kept at once.
    pub max_sessions: usize,
    /// `max_passkey_ceremonies`: passkey challenges waiting for their answers at once, from every browser.
    pub max_passkey_ceremonies: usize,
    /// `max_sessions_per_user`: sign-ins one account keeps; the oldest goes when another comes.
    pub max_sessions_per_user: usize,
    /// `max_hosts`: hosts running at once.
    pub max_hosts: usize,
    /// `max_relays_per_user`: channels one user may hold open.
    pub max_relays_per_user: usize,
    /// `max_message_bytes`: the largest message a channel carries either way.
    pub max_message: usize,
    /// `ping_seconds`: how often a relayed channel is pinged, so a proxy that cuts a silent connection keeps it; a channel that
    /// has not answered two pings in a row is closed. 0 sends none.
    pub ping: Duration,
    /// `request_seconds`: how long a request has to arrive.
    pub request: Duration,
    /// `keep_alive_seconds`: how long an idle connection is kept.
    pub keep_alive: Duration,
    /// `max_requests`: requests one connection serves.
    pub max_requests: usize,
    /// `office`: serve the Office add-in's pages under `/office/` and let a sign-in end in the Office dialog, with a cookie the
    /// task pane's frame can carry. Off by default: with it off `/office/...` is an ordinary path of the signed-in site.
    pub office: bool,
    /// `office_frames`: with `office`, origins besides the built-in ones that may frame the add-in's pages; each `https`, a host
    /// that may start with `*.` and then holds a dot more, and an optional port.
    pub office_frames: Vec<String>,
    /// `office_handoff_seconds`: how long a sign-in that ended in the Office dialog waits for the task pane to claim it.
    pub office_handoff: Duration,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            socket: Some(PathBuf::from("/run/canoa-portal/portal.sock")),
            socket_group: None,
            listen: None,
            site: None,
            brand: None,
            base_path: "/".to_owned(),
            adjust_contrast: true,
            instances: InstanceSettings::default(),
            pam_service: "canoa".to_owned(),
            min_uid: 1000,
            groups: Vec::new(),
            authenticators: vec![Entry::new("coqui_access_system")],
            sign_in_policy: None,
            matcher: None,
            certificate_header: "x-client-cert".to_owned(),
            libraries_any_owner: false,
            enrol: Duration::from_secs(10 * 60),
            pending: Duration::from_secs(5 * 60),
            max_pending_tries: 5,
            max_factor_failures_per_person: 5,
            max_factor_failures_per_day: 20,
            factor_day: Duration::from_secs(24 * 3600),
            hosts: Vec::new(),
            trusted_proxies: Vec::new(),
            client_address_header: "x-forwarded-for".to_owned(),
            session: Duration::from_secs(8 * 3600),
            idle: Duration::from_secs(30 * 60),
            start: Duration::from_secs(20),
            pair: Duration::from_secs(8),
            max_failures_per_pair: 3,
            max_failures_per_address: 10,
            slow_after_user_failures: 4,
            slow: Duration::from_secs(2),
            failure_window: Duration::from_secs(15 * 60),
            failure_floor: Duration::from_secs(2),
            max_connections: 256,
            max_sign_ins: 8,
            max_sessions: 1024,
            max_passkey_ceremonies: 1024,
            max_sessions_per_user: 8,
            max_hosts: 64,
            max_relays_per_user: 16,
            max_message: 4 * 1024 * 1024,
            ping: Duration::from_secs(20),
            request: Duration::from_secs(10),
            keep_alive: Duration::from_secs(30),
            max_requests: 1000,
            office: false,
            office_frames: Vec::new(),
            office_handoff: Duration::from_secs(60),
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawInstances {
    controller: Option<String>,
    library: Option<PathBuf>,
    settings: Option<serde_json::Map<String, serde_json::Value>>,
    identity: Option<RawIdentity>,
    map: Option<MapMode>,
    rights: Option<RightsMode>,
    storage: Option<StorageMode>,
    storage_bytes: Option<u64>,
    cpu_millis: Option<u32>,
    memory_bytes: Option<u64>,
    pids: Option<u32>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawIdentity {
    source: Option<IdSource>,
    ledger: Option<PathBuf>,
    outer_base: Option<u64>,
    map_size: Option<u32>,
    people: Option<u32>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawEntry {
    provider: String,
    library: Option<PathBuf>,
    config: Option<serde_json::Map<String, serde_json::Value>>,
    enrol: Option<bool>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawMatcherRule {
    by: String,
    template: String,
    domain: Option<String>,
    pins: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawPolicy {
    provider: Option<String>,
    library: Option<PathBuf>,
    config: Option<serde_json::Map<String, serde_json::Value>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Raw {
    socket: Option<PathBuf>,
    socket_group: Option<String>,
    listen: Option<String>,
    site: Option<PathBuf>,
    brand: Option<PathBuf>,
    base_path: Option<String>,
    adjust_contrast: Option<bool>,
    instances: Option<RawInstances>,
    pam_service: Option<String>,
    min_uid: Option<u32>,
    groups: Option<Vec<String>>,
    authenticators: Option<Vec<RawEntry>>,
    sign_in_policy: Option<RawPolicy>,
    matcher: Option<Vec<RawMatcherRule>>,
    certificate_header: Option<String>,
    enrol_seconds: Option<u64>,
    pending_seconds: Option<u64>,
    max_pending_tries: Option<usize>,
    max_factor_failures_per_person: Option<usize>,
    max_factor_failures_per_day: Option<usize>,
    factor_day_seconds: Option<u64>,
    libraries_any_owner: Option<bool>,
    hosts: Option<Vec<String>>,
    trusted_proxies: Option<Vec<String>>,
    client_address_header: Option<String>,
    session_seconds: Option<u64>,
    idle_seconds: Option<u64>,
    start_seconds: Option<u64>,
    pair_seconds: Option<u64>,
    max_failures_per_pair: Option<usize>,
    max_failures_per_address: Option<usize>,
    slow_after_user_failures: Option<usize>,
    slow_seconds: Option<u64>,
    failure_window_seconds: Option<u64>,
    failure_floor_seconds: Option<u64>,
    max_connections: Option<usize>,
    max_sign_ins: Option<usize>,
    max_sessions: Option<usize>,
    max_passkey_ceremonies: Option<usize>,
    max_sessions_per_user: Option<usize>,
    max_hosts: Option<usize>,
    max_relays_per_user: Option<usize>,
    max_message_bytes: Option<usize>,
    ping_seconds: Option<u64>,
    request_seconds: Option<u64>,
    keep_alive_seconds: Option<u64>,
    max_requests: Option<usize>,
    office: Option<bool>,
    office_frames: Option<Vec<String>>,
    office_handoff_seconds: Option<u64>,
}

impl Settings {
    /// The settings a file's text says, the rest at their defaults.
    ///
    /// # Errors
    ///
    /// A message naming the key, never its value, for text that is not TOML, a key the portal does not know, a `listen`
    /// beyond loopback, a unit with no `{user}`, or a limit of zero.
    pub fn from_toml(text: &str) -> Result<Self, String> {
        let table: toml::Table =
            toml::from_str(text).map_err(|error| error.message().to_owned())?;
        Self::from_table(&table)
    }

    /// The settings the `[portal]` table of canoa.cfg says, the rest at their defaults.
    ///
    /// # Errors
    ///
    /// As [`Settings::from_toml`], and for a provider's `config` that holds a secret as text.
    pub fn from_table(table: &toml::Table) -> Result<Self, String> {
        let raw: Raw = toml::Value::Table(table.clone())
            .try_into()
            .map_err(|error: toml::de::Error| error.message().to_owned())?;
        let mut settings = Self::default();
        settings.socket = raw.socket.or(settings.socket);
        settings.socket_group = raw.socket_group.or(settings.socket_group);
        if let Some(listen) = raw.listen {
            settings.listen = Some(
                listen
                    .parse()
                    .map_err(|_| "listen: not an ADDRESS:PORT".to_owned())?,
            );
        }
        settings.site = raw.site.or(settings.site);
        settings.brand = raw.brand.or(settings.brand);
        if let Some(path) = raw.base_path {
            settings.base_path = super::mount::normalise(&path)?;
        }
        settings.adjust_contrast = raw.adjust_contrast.unwrap_or(settings.adjust_contrast);
        if let Some(instances) = raw.instances {
            let before = settings.instances;
            let identity = instances.identity.unwrap_or(RawIdentity {
                source: None,
                ledger: None,
                outer_base: None,
                map_size: None,
                people: None,
            });
            settings.instances = InstanceSettings {
                controller: instances.controller.unwrap_or(before.controller),
                library: instances.library,
                settings: instances.settings.unwrap_or_default(),
                identity: IdentitySettings {
                    source: identity.source.unwrap_or(before.identity.source),
                    ledger: identity.ledger,
                    outer_base: identity.outer_base.unwrap_or(before.identity.outer_base),
                    map_size: identity.map_size.unwrap_or(before.identity.map_size),
                    people: identity.people.unwrap_or(before.identity.people),
                },
                map: instances.map.unwrap_or(before.map),
                rights: instances.rights.unwrap_or(before.rights),
                storage: instances.storage.unwrap_or(before.storage),
                storage_bytes: instances.storage_bytes,
                cpu_millis: instances.cpu_millis.unwrap_or(before.cpu_millis),
                memory_bytes: instances.memory_bytes.unwrap_or(before.memory_bytes),
                pids: instances.pids.unwrap_or(before.pids),
            };
        }
        if let Some(value) = raw.pam_service {
            settings.pam_service = value;
        }
        if let Some(value) = raw.min_uid {
            settings.min_uid = value;
        }
        settings.groups = raw.groups.unwrap_or(settings.groups);
        settings.libraries_any_owner = raw
            .libraries_any_owner
            .unwrap_or(settings.libraries_any_owner);
        if let Some(value) = raw.certificate_header {
            settings.certificate_header = value.to_ascii_lowercase();
        }
        if let Some(entries) = raw.authenticators {
            settings.authenticators = entries
                .into_iter()
                .map(|entry| Entry {
                    provider: entry.provider,
                    library: entry.library,
                    config: entry.config.unwrap_or_default(),
                    enrol: entry.enrol.unwrap_or(false),
                })
                .collect();
        }
        if let Some(policy) = raw.sign_in_policy {
            settings.sign_in_policy = Some(Entry {
                provider: policy
                    .provider
                    .unwrap_or_else(|| super::policy::RULES.to_owned()),
                library: policy.library,
                config: policy.config.unwrap_or_default(),
                enrol: false,
            });
        }
        if let Some(rules) = raw.matcher {
            settings.matcher = Some(
                rules
                    .into_iter()
                    .map(|rule| MatcherRule {
                        by: rule.by,
                        template: rule.template,
                        domain: rule.domain,
                        pins: rule.pins,
                    })
                    .collect(),
            );
        }
        settings.hosts = raw
            .hosts
            .unwrap_or(settings.hosts)
            .into_iter()
            .map(|name| name.to_ascii_lowercase())
            .collect();
        if let Some(proxies) = raw.trusted_proxies {
            settings.trusted_proxies = proxies
                .iter()
                .map(|text| text.parse())
                .collect::<Result<_, _>>()
                .map_err(|_| "trusted_proxies: not an address".to_owned())?;
        }
        if let Some(value) = raw.client_address_header {
            settings.client_address_header = value.to_ascii_lowercase();
        }
        let seconds = |value: Option<u64>, now: Duration| value.map_or(now, Duration::from_secs);
        settings.session = seconds(raw.session_seconds, settings.session);
        settings.idle = seconds(raw.idle_seconds, settings.idle);
        settings.enrol = seconds(raw.enrol_seconds, settings.enrol);
        settings.pending = seconds(raw.pending_seconds, settings.pending);
        settings.factor_day = seconds(raw.factor_day_seconds, settings.factor_day);
        settings.start = seconds(raw.start_seconds, settings.start);
        settings.pair = seconds(raw.pair_seconds, settings.pair);
        settings.slow = seconds(raw.slow_seconds, settings.slow);
        settings.failure_window = seconds(raw.failure_window_seconds, settings.failure_window);
        settings.failure_floor = seconds(raw.failure_floor_seconds, settings.failure_floor);
        settings.request = seconds(raw.request_seconds, settings.request);
        settings.keep_alive = seconds(raw.keep_alive_seconds, settings.keep_alive);
        settings.ping = seconds(raw.ping_seconds, settings.ping);
        let count = |value: Option<usize>, now: usize| value.unwrap_or(now);
        settings.max_failures_per_pair =
            count(raw.max_failures_per_pair, settings.max_failures_per_pair);
        settings.max_failures_per_address = count(
            raw.max_failures_per_address,
            settings.max_failures_per_address,
        );
        settings.slow_after_user_failures = count(
            raw.slow_after_user_failures,
            settings.slow_after_user_failures,
        );
        settings.max_pending_tries = count(raw.max_pending_tries, settings.max_pending_tries);
        settings.max_factor_failures_per_person = count(
            raw.max_factor_failures_per_person,
            settings.max_factor_failures_per_person,
        );
        settings.max_factor_failures_per_day = count(
            raw.max_factor_failures_per_day,
            settings.max_factor_failures_per_day,
        );
        settings.max_connections = count(raw.max_connections, settings.max_connections);
        settings.max_sign_ins = count(raw.max_sign_ins, settings.max_sign_ins);
        settings.max_sessions = count(raw.max_sessions, settings.max_sessions);
        settings.max_passkey_ceremonies =
            count(raw.max_passkey_ceremonies, settings.max_passkey_ceremonies);
        settings.max_sessions_per_user =
            count(raw.max_sessions_per_user, settings.max_sessions_per_user);
        settings.max_hosts = count(raw.max_hosts, settings.max_hosts);
        settings.max_relays_per_user = count(raw.max_relays_per_user, settings.max_relays_per_user);
        settings.max_message = count(raw.max_message_bytes, settings.max_message);
        settings.max_requests = count(raw.max_requests, settings.max_requests);
        settings.office = raw.office.unwrap_or(settings.office);
        settings.office_frames = raw.office_frames.unwrap_or(settings.office_frames);
        settings.office_handoff = seconds(raw.office_handoff_seconds, settings.office_handoff);
        settings.check()?;
        Ok(settings)
    }

    /// Refuses what would not work or would be unsafe.
    ///
    /// # Errors
    ///
    /// A message naming the setting.
    pub fn check(&self) -> Result<(), String> {
        if self.socket.is_none() && self.listen.is_none() {
            return Err("socket: the portal listens nowhere".to_owned());
        }
        if self.listen.is_some_and(|listen| !listen.ip().is_loopback()) {
            return Err("listen: only loopback; put a proxy on `socket` in front".to_owned());
        }
        if self
            .socket
            .as_ref()
            .is_some_and(|socket| !socket.is_absolute())
        {
            return Err("socket: an absolute path".to_owned());
        }
        if self.instances.controller.is_empty() {
            return Err("instances: `controller` names a provider".to_owned());
        }
        if self
            .instances
            .library
            .as_ref()
            .is_some_and(|library| !library.is_absolute())
        {
            return Err("instances: `library` is an absolute path".to_owned());
        }
        if self
            .instances
            .identity
            .ledger
            .as_ref()
            .is_some_and(|ledger| !ledger.is_absolute())
        {
            return Err("instances.identity: `ledger` is an absolute path".to_owned());
        }
        if let Some(problem) = self.instances.identity.range().problem() {
            return Err(format!("instances.identity: {problem}"));
        }
        if self.pam_service.is_empty() || self.pam_service.contains('/') {
            return Err("pam_service: a service name".to_owned());
        }
        if self
            .brand
            .as_ref()
            .is_some_and(|brand| !brand.is_absolute())
        {
            return Err("brand: an absolute path".to_owned());
        }
        if self.authenticators.is_empty() {
            return Err("authenticators: name at least one provider".to_owned());
        }
        if self
            .authenticators
            .iter()
            .filter(|entry| entry.enrol)
            .count()
            > 1
        {
            return Err("authenticators: at most one keeps enrolled certificates".to_owned());
        }
        if let Some(entry) = &self.sign_in_policy {
            if entry.provider.is_empty() {
                return Err("sign_in_policy: a provider id".to_owned());
            }
            if entry
                .library
                .as_ref()
                .is_some_and(|path| !path.is_absolute())
            {
                return Err("sign_in_policy: `library` is an absolute path".to_owned());
            }
        }
        // canoa.cfg's system layer is read by every user's host, so a provider names a variable that holds a secret and never holds it.
        for (what, config) in self
            .authenticators
            .iter()
            .map(|entry| ("authenticators", &entry.config))
            .chain(
                self.sign_in_policy
                    .iter()
                    .map(|entry| ("sign_in_policy", &entry.config)),
            )
        {
            if let Some(key) = literal_secret(config) {
                return Err(format!(
                    "{what}: `{key}` holds a secret as text; name the environment variable that holds it (`{key}_env`), since every user's host reads this file"
                ));
            }
        }
        for entry in &self.authenticators {
            if entry.provider.is_empty() {
                return Err("authenticators: a provider id".to_owned());
            }
            if entry
                .library
                .as_ref()
                .is_some_and(|path| !path.is_absolute())
            {
                return Err("authenticators: `library` is an absolute path".to_owned());
            }
        }
        if self.certificate_header.is_empty()
            || !self
                .certificate_header
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
        {
            return Err("certificate_header: a header name".to_owned());
        }
        if super::mount::normalise(&self.base_path).as_deref().ok() != Some(self.base_path.as_str())
        {
            return Err("base_path: a path of words between slashes, such as /canoa/".to_owned());
        }
        if self.min_uid == 0 {
            return Err("min_uid: at least 1; root never signs in".to_owned());
        }
        if !self
            .office_frames
            .iter()
            .all(|source| crate::web::frame_source(source))
        {
            return Err(
                "office_frames: each an https origin, a host that may start with *. and holds a dot more, with an optional port"
                    .to_owned(),
            );
        }
        for (name, zero) in [
            ("max_connections", self.max_connections == 0),
            ("max_sign_ins", self.max_sign_ins == 0),
            ("max_sessions", self.max_sessions == 0),
            ("max_passkey_ceremonies", self.max_passkey_ceremonies == 0),
            ("max_sessions_per_user", self.max_sessions_per_user == 0),
            ("max_hosts", self.max_hosts == 0),
            ("max_relays_per_user", self.max_relays_per_user == 0),
            ("max_message_bytes", self.max_message == 0),
            ("max_requests", self.max_requests == 0),
            ("max_failures_per_pair", self.max_failures_per_pair == 0),
            (
                "max_failures_per_address",
                self.max_failures_per_address == 0,
            ),
            ("max_pending_tries", self.max_pending_tries == 0),
            (
                "max_factor_failures_per_person",
                self.max_factor_failures_per_person == 0,
            ),
            ("pending_seconds", self.pending.is_zero()),
            ("factor_day_seconds", self.factor_day.is_zero()),
            (
                "max_factor_failures_per_day",
                self.max_factor_failures_per_day == 0,
            ),
            ("session_seconds", self.session.is_zero()),
            ("idle_seconds", self.idle.is_zero()),
            ("start_seconds", self.start.is_zero()),
            ("failure_window_seconds", self.failure_window.is_zero()),
            ("request_seconds", self.request.is_zero()),
            ("keep_alive_seconds", self.keep_alive.is_zero()),
            ("office_handoff_seconds", self.office_handoff.is_zero()),
        ] {
            if zero {
                return Err(format!("{name}: at least 1"));
            }
        }
        Ok(())
    }
}

/// The key of the first value in `config` that looks like a secret written out: a text under a name with `password`, `secret`,
/// `token` or `key` among its words, unless the last word says it names a place (`_env`, `_file`, `_path`, `_var`).
fn literal_secret(config: &serde_json::Map<String, serde_json::Value>) -> Option<String> {
    for (key, value) in config {
        let lower = key.to_ascii_lowercase();
        let words: Vec<&str> = lower.split(['_', '-', '.']).collect();
        let names_a_place = words
            .last()
            .is_some_and(|last| matches!(*last, "env" | "file" | "path" | "var" | "name" | "id"));
        let secret = words
            .iter()
            .any(|word| matches!(*word, "password" | "secret" | "token" | "key"));
        match value {
            serde_json::Value::String(text) if secret && !names_a_place && !text.is_empty() => {
                return Some(key.clone());
            }
            serde_json::Value::Object(inner) => {
                if let Some(found) = literal_secret(inner) {
                    return Some(format!("{key}.{found}"));
                }
            }
            _ => {}
        }
    }
    None
}

impl Settings {
    /// The program the system controller starts units with: `systemctl` of `[instances.settings]`, or `systemctl`.
    fn helper(&self) -> PathBuf {
        self.instances
            .settings
            .get("systemctl")
            .and_then(serde_json::Value::as_str)
            .map_or_else(|| PathBuf::from("systemctl"), PathBuf::from)
    }

    /// Refuses a root helper (`systemctl` of `[instances.settings]` when it is `canoa-instance`) whose `MIN_UID` or `ALLOWED_GROUPS` is not this
    /// portal's `min_uid` or `groups`: the helper is root's own copy, which the portal cannot write, and the two must say the
    /// same. A helper that cannot be read, or is another program, is not checked.
    ///
    /// # Errors
    ///
    /// A message naming the setting and the helper's value.
    pub fn check_helper(&self) -> Result<(), String> {
        let helper = self.helper();
        if helper.file_name().and_then(|name| name.to_str()) != Some("canoa-instance") {
            return Ok(());
        }
        let Ok(text) = std::fs::read_to_string(&helper) else {
            return Ok(());
        };
        let value = |name: &str| {
            text.lines()
                .find_map(|line| line.strip_prefix(name)?.strip_prefix('='))
                .map(|value| value.trim().trim_matches('"').to_owned())
        };
        if let Some(min) = value("MIN_UID")
            && min.parse::<u32>().ok() != Some(self.min_uid)
        {
            return Err(format!(
                "min_uid: {} here, {min} in {}: root's copy and this one must say the same",
                self.min_uid,
                helper.display()
            ));
        }
        if let Some(allowed) = value("ALLOWED_GROUPS") {
            let mut theirs: Vec<&str> = allowed.split_whitespace().collect();
            let mut ours: Vec<&str> = self.groups.iter().map(String::as_str).collect();
            theirs.sort_unstable();
            ours.sort_unstable();
            if theirs != ours {
                return Err(format!(
                    "groups: {ours:?} here, {theirs:?} in {}: root's copy and this one must say the same",
                    helper.display()
                ));
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::Settings;

    #[test]
    fn a_table_of_canoa_cfg_is_read_as_the_file_was() {
        let table: toml::Table = toml::from_str(
            "idle_seconds = 5\n[[authenticators]]\nprovider = \"coqui_access_system\"\n[authenticators.config]\nbind_password_env = \"LDAP_PASSWORD\"\n",
        )
        .unwrap();
        let settings = Settings::from_table(&table).unwrap();
        assert_eq!(settings.idle.as_secs(), 5);
        assert_eq!(settings.authenticators.len(), 1);
        assert_eq!(settings, Settings::from_toml(&table.to_string()).unwrap());
    }

    #[test]
    fn a_secret_written_out_in_a_providers_config_is_refused_and_a_variable_is_not() {
        for text in [
            "[[authenticators]]\nprovider = \"p\"\n[authenticators.config]\nbind_password = \"hunter2\"\n",
            "[[authenticators]]\nprovider = \"p\"\n[authenticators.config.ldap]\napi_token = \"abc\"\n",
            "[sign_in_policy.config]\nsecret = \"x\"\n",
        ] {
            let refused = Settings::from_toml(text).expect_err(text);
            assert!(refused.contains("environment variable"), "{refused}");
            assert!(
                !refused.contains("hunter2"),
                "a value is never printed: {refused}"
            );
        }
        let fine = "[[authenticators]]\nprovider = \"p\"\n[authenticators.config]\nbind_password_env = \"X\"\nkey_file = \"/etc/k\"\nhost = \"ldap\"\n";
        Settings::from_toml(fine).unwrap();
    }

    #[test]
    fn the_root_helper_and_the_portal_must_say_the_same_min_uid_and_groups() {
        let dir = std::env::temp_dir().join(format!("canoa-helper-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let helper = dir.join("canoa-instance");
        std::fs::write(
            &helper,
            "#!/bin/sh\nMIN_UID=1000\nPREFIX=canoa\nALLOWED_GROUPS=\"b a\"\n",
        )
        .unwrap();
        let named = |path: &std::path::Path| {
            let mut instances = super::InstanceSettings::default();
            instances.settings.insert(
                "systemctl".to_owned(),
                path.to_string_lossy().into_owned().into(),
            );
            instances
        };
        let mut settings = Settings {
            instances: named(&helper),
            min_uid: 1000,
            groups: vec!["a".to_owned(), "b".to_owned()],
            ..Settings::default()
        };
        settings.check_helper().unwrap();
        settings.min_uid = 500;
        assert!(settings.check_helper().unwrap_err().starts_with("min_uid"));
        settings.min_uid = 1000;
        settings.groups = vec!["a".to_owned()];
        assert!(settings.check_helper().unwrap_err().starts_with("groups"));
        settings.instances = named(&dir.join("systemctl"));
        settings.check_helper().unwrap();
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn an_empty_file_is_the_defaults() {
        assert_eq!(Settings::from_toml("").unwrap(), Settings::default());
    }

    #[test]
    fn what_the_file_says_replaces_the_default_and_the_rest_stays() {
        let settings = Settings::from_toml(
            "idle_seconds = 5\nhosts = [\"Canoa.Example\"]\nlisten = \"127.0.0.1:0\"\nmax_hosts = 3",
        )
        .unwrap();
        assert_eq!(settings.idle.as_secs(), 5);
        assert_eq!(settings.hosts, ["canoa.example"]);
        assert_eq!(settings.max_hosts, 3);
        assert_eq!(settings.max_failures_per_pair, 3);
        assert!(settings.socket.is_some());
    }

    #[test]
    fn the_instance_controller_is_the_systems_unless_the_file_names_another_and_keeps_its_own_settings()
     {
        let defaults = Settings::default().instances;
        assert_eq!(defaults.controller, "system");
        assert!(defaults.library.is_none() && defaults.settings.is_empty());
        let settings = Settings::from_toml(
            "[instances]\ncontroller = \"other\"\nlibrary = \"/opt/other.so\"\n[instances.settings]\nunit = \"canoa@{user}.service\"\nelevate = [\"sudo\", \"-n\"]",
        )
        .unwrap();
        assert_eq!(settings.instances.controller, "other");
        assert_eq!(
            settings.instances.library.as_deref(),
            Some(std::path::Path::new("/opt/other.so"))
        );
        assert_eq!(settings.instances.settings["unit"], "canoa@{user}.service");
    }

    #[test]
    fn a_channel_is_pinged_every_twenty_seconds_unless_the_file_says_otherwise() {
        assert_eq!(Settings::default().ping.as_secs(), 20);
        assert_eq!(
            Settings::from_toml("ping_seconds = 5")
                .unwrap()
                .ping
                .as_secs(),
            5
        );
        assert!(
            Settings::from_toml("ping_seconds = 0")
                .unwrap()
                .ping
                .is_zero()
        );
    }

    #[test]
    fn the_second_step_and_matcher_settings_read_and_default() {
        let defaults = Settings::default();
        assert_eq!(
            (
                defaults.pending.as_secs(),
                defaults.max_pending_tries,
                defaults.max_factor_failures_per_person,
                defaults.matcher.is_none()
            ),
            (300, 5, 5, true)
        );
        let settings = Settings::from_toml(
            "pending_seconds = 60\nmax_pending_tries = 2\nmax_factor_failures_per_person = 3\nmatcher = [{ by = \"name\", template = \"{san.upn|local}\", domain = \"corp.example\" }]",
        )
        .unwrap();
        assert_eq!(
            (
                settings.pending.as_secs(),
                settings.max_pending_tries,
                settings.max_factor_failures_per_person
            ),
            (60, 2, 3)
        );
        let rules = settings.matcher.unwrap();
        assert_eq!(rules.len(), 1);
        assert_eq!(rules[0].domain.as_deref(), Some("corp.example"));
    }

    #[test]
    fn the_authenticators_default_to_the_system_and_read_in_order_with_their_configuration() {
        assert_eq!(
            Settings::default()
                .authenticators
                .iter()
                .map(|entry| entry.provider.as_str())
                .collect::<Vec<_>>(),
            ["coqui_access_system"]
        );
        let settings = Settings::from_toml(
            r#"authenticators = [
                { provider = "coqui_access_mtls", library = "/opt/canoa/libmtls.so", config = { trust = "ca", ca_file = "x-client-cert" } },
                { provider = "coqui_access_system" },
            ]"#,
        )
        .unwrap();
        let ids: Vec<_> = settings
            .authenticators
            .iter()
            .map(|e| e.provider.as_str())
            .collect();
        assert_eq!(ids, ["coqui_access_mtls", "coqui_access_system"]);
        assert_eq!(
            settings.authenticators[0].config["ca_file"],
            "x-client-cert"
        );
        // A configuration's values are for the provider; the log and a panic never carry them.
        let shown = format!("{:?}", settings.authenticators[0]);
        assert!(shown.contains("ca_file") && !shown.contains("x-client-cert"));
    }

    #[test]
    fn a_listen_beyond_loopback_an_unknown_key_and_a_zero_limit_are_refused() {
        for text in [
            "listen = \"0.0.0.0:7890\"",
            "pasword = 1",
            "max_sessions = 0",
            "max_passkey_ceremonies = 0",
            "max_hosts = 0",
            "max_failures_per_pair = 0",
            "[instances]\ncontroller = \"\"",
            "[instances]\nlibrary = \"relative.so\"",
            "[instances]\nunit = \"canoa.service\"",
            "unit = \"canoa@{user}.service\"",
            "socket_dir = \"/run/canoa\"",
            "systemctl = \"systemctl\"",
            "elevate = []",
            "pam_service = \"../x\"",
            "idle_seconds = 0",
            "matcher_directory = \"x\"",
            "pending_seconds = 0",
            "max_pending_tries = 0",
            "max_factor_failures_per_person = 0",
            "matcher = [{ by = \"name\" }]",
            "matcher = [{ by = \"name\", template = \"{san.upn}\", extra = 1 }]",
            "min_uid = 0",
            "authenticators = []",
            "authenticators = [{ provider = \"\" }]",
            "authenticators = [{ provider = \"x\", library = \"x.so\" }]",
            "authenticators = [{ provider = \"x\", extra = 1 }]",
            "socket = \"relative.sock\"",
        ] {
            assert!(Settings::from_toml(text).is_err(), "{text}");
        }
    }
}
