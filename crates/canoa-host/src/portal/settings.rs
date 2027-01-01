//! The portal's settings: the `[portal]` table of canoa.cfg's system layer, every key with a default.

use core::net::SocketAddr;
use core::time::Duration;
use std::path::PathBuf;

use coqui_access_system::AccountCheck;
use coqui_acp_api::guatiao::{FromValue, Map, MapError, Schema, ToValue, TryAsRef, Value};

/// One authenticator of the sign-in list: a coqui-access provider and the configuration it is built from.
#[derive(Clone, PartialEq, Eq, ToValue, FromValue, Schema)]
#[map(crate = ::coqui_acp_api::guatiao, deny_unknown_fields)]
#[non_exhaustive]
pub struct Entry {
    /// The provider's id: `coqui_access_system` is built in; any other comes from `library`. An authenticator names one; a
    /// sign-in policy that names none is the rules provider.
    #[map(default)]
    pub provider: String,
    /// The Guatiao library that provides it, for a provider that is not built in.
    pub library: Option<PathBuf>,
    /// What the provider is configured with, checked against its own schema when the portal starts.
    #[map(default)]
    pub config: Map,
    /// `enrol`: this provider keeps the certificates people pin to their accounts, through its account kind. Only a provider that
    /// takes a certificate and trusts pinned ones (`trust` of `pinned` or `pinned-or-ca`) can; at most one entry says so.
    #[map(default)]
    pub enrol: bool,
}

impl Entry {
    /// An entry for `provider` with its default configuration.
    #[must_use]
    pub fn new(provider: impl Into<String>) -> Self {
        Self {
            provider: provider.into(),
            library: None,
            config: Map::new(),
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
#[derive(Clone, Debug, PartialEq, Eq, ToValue, FromValue, Schema)]
#[map(crate = ::coqui_acp_api::guatiao, deny_unknown_fields)]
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
    /// The issuers the rule believes, each as its `issuer.dn` text compared exactly. A rule with `last:<c>`, which takes
    /// the end of a value, names this or `pins`.
    pub issuer: Option<Vec<String>>,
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
            issuer: None,
        }
    }
}

/// Where the portal listens when no file says.
const DEFAULT_SOCKET: &str = "/run/canoa-portal/portal.sock";

/// Where the portal keeps the sessions of signed-in browsers and its people when `database` does not say.
pub const DEFAULT_DATABASE: &str = "/var/lib/canoa-portal/portal.sqlite3";

/// Where a person's key comes from (`[instances.identity] source`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, ToValue, FromValue, Schema)]
#[map(crate = ::coqui_acp_api::guatiao, rename_all = "kebab-case")]
pub enum IdSource {
    /// The id the sign-in gave (`uid:N`): a person keeps their slot when they are renamed.
    #[default]
    SignIn,
    /// The portal's own: the key is the name (`name:NAME`), whatever id the sign-in gave.
    Generated,
}

/// Who says whether an account may sign in now (`account_check`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, ToValue, FromValue, Schema)]
#[map(crate = ::coqui_acp_api::guatiao, rename_all = "kebab-case")]
pub enum AccountCheckMode {
    /// The `account` lines of the portal's PAM service.
    #[default]
    Pam,
    /// Nobody: every account the machine knows is found.
    Off,
}

impl From<AccountCheckMode> for AccountCheck {
    fn from(mode: AccountCheckMode) -> Self {
        match mode {
            AccountCheckMode::Pam => Self::Pam,
            AccountCheckMode::Off => Self::Off,
        }
    }
}

/// What the portal does when a controller cannot give each person ids of their own (`[instances] map`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, ToValue, FromValue, Schema)]
#[map(crate = ::coqui_acp_api::guatiao, rename_all = "snake_case")]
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
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, ToValue, FromValue, Schema)]
#[map(crate = ::coqui_acp_api::guatiao, rename_all = "kebab-case")]
pub enum RightsMode {
    /// Their name on user id 0, with no `sudo`.
    #[default]
    RootAlias,
    /// An ordinary user with `sudo` and no password.
    Sudo,
}

/// Where a person's files live (`[instances] storage`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, ToValue, FromValue, Schema)]
#[map(crate = ::coqui_acp_api::guatiao, rename_all = "snake_case")]
pub enum StorageMode {
    /// A volume that outlives the instance.
    #[default]
    Persistent,
    /// What the instance has while it exists.
    Instance,
}

/// `[instances.identity]`: who a person is to the controller, and the ids outside a container that are theirs.
#[derive(Clone, Debug, PartialEq, Eq, ToValue, FromValue, Schema)]
#[map(crate = ::coqui_acp_api::guatiao, deny_unknown_fields, default)]
#[non_exhaustive]
pub struct IdentitySettings {
    /// `source`: `sign-in` (default) or `generated`.
    pub source: IdSource,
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
#[derive(Clone, Debug, PartialEq, Eq, ToValue, FromValue, Schema)]
#[map(crate = ::coqui_acp_api::guatiao, deny_unknown_fields, default)]
#[non_exhaustive]
pub struct InstanceSettings {
    /// `controller`: the provider's id; `system` runs each host as the person's account through systemd.
    pub controller: String,
    /// `library`: the Guatiao library that provides a controller that is not built in.
    pub library: Option<PathBuf>,
    /// `settings`: the provider's own keys, checked against its schema when the portal binds.
    pub settings: Map,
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
            settings: Map::new(),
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
#[derive(Clone, Debug, PartialEq, Eq, ToValue, FromValue, Schema)]
#[map(crate = ::coqui_acp_api::guatiao, deny_unknown_fields, default)]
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
    /// `database`: the SQLite file, in the portal's state folder, that keeps the sessions of signed-in browsers, so that a
    /// restart signs nobody out, and the people the portal gave a slot (`canoa portal people`). It holds digests of what browsers
    /// carry, never what signs one in; the portal makes it readable by its own account alone. A file that cannot be opened stops
    /// the portal at its start.
    pub database: PathBuf,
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
    /// `pam_service`: the PAM service that checks a password and, with `account_check`, whether an account may sign in. Its file
    /// needs `auth` and `account` lines.
    pub pam_service: String,
    /// `account_check`: `pam` (the default) asks PAM's `account` lines at every lookup of an account, whatever it signs in with, and
    /// the portal does not start where the service has none; `off` asks nothing, so an expired account still signs in with anything
    /// but its password.
    pub account_check: AccountCheckMode,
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
    /// `certificate_header`: the header the proxy puts a client certificate in, leaf first: base64 DER separated by commas
    /// (HAProxy's `ssl_c_der,base64`, Traefik), or PEM, plain, folded onto one line (nginx's `$ssl_client_cert`) or
    /// percent-encoded (nginx's `$ssl_client_escaped_cert`), told apart by its content. At most 8 certificates and 16 KiB; one
    /// sent twice, longer, or holding a certificate that does not parse is refused as unreadable. It is read only on `socket`,
    /// and the proxy must set it on every request, so that none the browser sent passes through.
    pub certificate_header: String,
    /// `libraries_any_owner`: load a provider's `library` whoever owns it and whoever may write it. By default the file and every
    /// directory above it must be owned by root and writable by no group or other, since the portal runs the library's code.
    pub libraries_any_owner: bool,
    /// `enrol_seconds`: how long after a password sign-in a session may pin a certificate. A session opened any other way never
    /// may. It is also how long a person has, once they have shown the factors the policy's `enrol` rule asks for, to set up a
    /// one-time code.
    #[map(rename = "enrol_seconds", with = seconds)]
    pub enrol: Duration,
    /// `pending_seconds`: how long a sign-in that has passed a step waits for the next one.
    #[map(rename = "pending_seconds", with = seconds)]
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
    #[map(rename = "factor_day_seconds", with = seconds)]
    pub factor_day: Duration,
    /// `hosts`: names a request may carry in `Host`, besides `localhost` and addresses; an `Origin` must match `Host`.
    pub hosts: Vec<String>,
    /// `trusted_proxies`: addresses (`10.0.0.1`) and networks (`10.0.0.0/24`) in `client_address_header` that are proxies of
    /// ours and so not the browser's. `any` and a network of prefix 0 are refused.
    pub trusted_proxies: Vec<String>,
    /// `client_address_header`: the header the proxy puts the browser's address in; on `socket`, read from the right, the first
    /// address that is not a trusted proxy is the browser's. A hop that is not an address ends the reading: the browser's
    /// address is then not known. `forwarded` is refused (it lists no bare addresses).
    pub client_address_header: String,
    /// `session_seconds`: how long a sign-in lasts.
    #[map(rename = "session_seconds", with = seconds)]
    pub session: Duration,
    /// `idle_seconds`: how long a host nobody uses runs on.
    #[map(rename = "idle_seconds", with = seconds)]
    pub idle: Duration,
    /// `start_seconds`: how long a started host has to answer.
    #[map(rename = "start_seconds", with = seconds)]
    pub start: Duration,
    /// `pair_seconds`: how long an introduced key is waited for.
    #[map(rename = "pair_seconds", with = seconds)]
    pub pair: Duration,
    /// `max_failures_per_pair`: failed sign-ins one address may make for one account in the window, by one method, and failed
    /// certificate or passkey sign-ins from one address. Keep it, with the others, below the directory's own lockout threshold:
    /// they are the directory's only protection from a guessing browser.
    pub max_failures_per_pair: usize,
    /// `max_failures_per_address`: failed sign-ins one address (an IPv6 one by its /64) may make for any accounts by one method,
    /// and every browser whose address is not known together.
    pub max_failures_per_address: usize,
    /// `slow_after_user_failures`: failures for one account, from anywhere, from which on each further try waits.
    pub slow_after_user_failures: usize,
    /// `slow_seconds`: how long each failure from that one on adds to a try's wait, up to thirty times it.
    #[map(rename = "slow_seconds", with = seconds)]
    pub slow: Duration,
    /// `failure_window_seconds`: the window.
    #[map(rename = "failure_window_seconds", with = seconds)]
    pub failure_window: Duration,
    /// `failure_floor_seconds`: a failed sign-in is answered no sooner than this after its request began, whatever it failed
    /// for, so its time says nothing of whether the account exists.
    #[map(rename = "failure_floor_seconds", with = seconds)]
    pub failure_floor: Duration,
    /// `max_connections`: browsers served at once.
    pub max_connections: usize,
    /// `max_sign_ins`: password checks under way at once.
    pub max_sign_ins: usize,
    /// `max_sessions`: sign-ins kept at once.
    pub max_sessions: usize,
    /// `max_passkey_ceremonies`: passkey challenges waiting for their answers at once, from every browser.
    pub max_passkey_ceremonies: usize,
    /// `max_sessions_per_user`: sign-ins one account keeps; the one unused longest goes when another comes.
    pub max_sessions_per_user: usize,
    /// `max_hosts`: hosts running at once.
    pub max_hosts: usize,
    /// `max_relays_per_user`: channels one user may hold open.
    pub max_relays_per_user: usize,
    /// `max_message_bytes`: the largest message a channel carries either way.
    #[map(rename = "max_message_bytes")]
    pub max_message: usize,
    /// `ping_seconds`: how often a relayed channel is pinged, so a proxy that cuts a silent connection keeps it; a channel that
    /// has not answered two pings in a row is closed. 0 sends none.
    #[map(rename = "ping_seconds", with = seconds)]
    pub ping: Duration,
    /// `request_seconds`: how long a request has to arrive.
    #[map(rename = "request_seconds", with = seconds)]
    pub request: Duration,
    /// `keep_alive_seconds`: how long an idle connection is kept.
    #[map(rename = "keep_alive_seconds", with = seconds)]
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
    #[map(rename = "office_handoff_seconds", with = seconds)]
    pub office_handoff: Duration,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            socket: Some(PathBuf::from(DEFAULT_SOCKET)),
            socket_group: None,
            listen: None,
            site: None,
            database: PathBuf::from(DEFAULT_DATABASE),
            brand: None,
            base_path: "/".to_owned(),
            adjust_contrast: true,
            instances: InstanceSettings::default(),
            pam_service: "canoa".to_owned(),
            account_check: AccountCheckMode::Pam,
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

/// A duration written as whole seconds, under a key that ends in `_seconds`.
mod seconds {
    use core::time::Duration;

    use coqui_acp_api::guatiao::schema::KindBuilder;
    use coqui_acp_api::guatiao::{Alloc, FromValue, MapError, Schema, ToValue, Value, ValueError};

    pub(super) fn to_value_in(duration: &Duration, alloc: Alloc) -> Result<Value, ValueError> {
        duration.as_secs().to_value_in(alloc)
    }

    pub(super) fn from_value(value: &Value) -> Result<Duration, MapError> {
        u64::from_value(value).map(Duration::from_secs)
    }

    pub(super) fn kind(alloc: Alloc) -> KindBuilder {
        u64::kind(alloc).description("whole seconds")
    }
}

/// A refusal of the portal's table in words: the key's path and what it needs, never a value, and never the text of a key nobody
/// declares (it is the person's own and may be a pasted secret).
fn refusal(error: &MapError) -> String {
    match error {
        MapError::BadValue { key, expected } if expected == "a declared field" => {
            let key = crate::closest::dotted(key);
            let (parent, last) = key.rsplit_once('.').unwrap_or(("", &key));
            let said = crate::closest::unknown_with::<Settings>(
                "a setting the portal does not know",
                parent,
                last,
            );
            if parent.is_empty() {
                said
            } else {
                format!("{parent}: {said}")
            }
        }
        MapError::BadValue { key, expected } => format!("{key}: not {expected}"),
        MapError::MissingKey { key } => format!("{key}: a value is required"),
        MapError::WrongType { key, .. } => format!("{key}: the wrong kind of value"),
        _ => "not of the expected shape".to_owned(),
    }
}

impl Settings {
    /// The settings the `[portal]` table of canoa.cfg says, the rest at their defaults.
    ///
    /// # Errors
    ///
    /// A message naming the key, never its value, for a key the portal does not know, a value of the wrong kind, a `listen` beyond
    /// loopback, a base path that is not one, a limit of zero, or a provider's `config` that holds a secret as text.
    pub fn from_value(value: &Value) -> Result<Self, String> {
        let mut settings =
            <Self as FromValue>::from_value(value).map_err(|error| refusal(&error))?;
        // A table that names no socket listens where the portal always has.
        settings.socket = settings.socket.or_else(|| Self::default().socket);
        settings.base_path = super::mount::normalise(&settings.base_path)?;
        settings.certificate_header = settings.certificate_header.to_ascii_lowercase();
        settings.client_address_header = settings.client_address_header.to_ascii_lowercase();
        for name in &mut settings.hosts {
            *name = name.to_ascii_lowercase();
        }
        if let Some(policy) = &mut settings.sign_in_policy {
            if policy.enrol {
                return Err(
                    "sign_in_policy: `enrol` is for the authenticators, which keep certificates"
                        .to_owned(),
                );
            }
            if policy.provider.is_empty() {
                policy.provider = super::policy::RULES.to_owned();
            }
        }
        settings.check()?;
        Ok(settings)
    }

    /// Refuses what would not work or would be unsafe.
    ///
    /// # Errors
    ///
    /// A message naming the setting.
    pub fn check(&self) -> Result<(), String> {
        self.proxies()?;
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
        if !self.database.is_absolute() {
            return Err("database: an absolute path".to_owned());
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
fn literal_secret(config: &Map) -> Option<String> {
    for entry in config {
        let (key, value) = (entry.key(), entry.value());
        let lower = key.to_ascii_lowercase();
        let words: Vec<&str> = lower.split(['_', '-', '.']).collect();
        let names_a_place = words
            .last()
            .is_some_and(|last| matches!(*last, "env" | "file" | "path" | "var" | "name" | "id"));
        let secret = words
            .iter()
            .any(|word| matches!(*word, "password" | "secret" | "token" | "key"));
        if let Some(text) = TryAsRef::<str>::try_as_ref(value) {
            if secret && !names_a_place && !text.is_empty() {
                return Some(key.to_owned());
            }
        } else if let Some(inner) = TryAsRef::<Map>::try_as_ref(value)
            && let Some(found) = literal_secret(inner)
        {
            return Some(format!("{key}.{found}"));
        }
    }
    None
}

/// The text at `path` below `config`, each step a table: `["source", "file", "path"]`.
pub(super) fn text_at<'a>(config: &'a Map, path: &[&str]) -> Option<&'a str> {
    let (last, steps) = path.split_last()?;
    let mut table = config;
    for step in steps {
        table = TryAsRef::<Map>::try_as_ref(table.get(step)?)?;
    }
    TryAsRef::<str>::try_as_ref(table.get(last)?)
}

impl Settings {
    /// The program the system controller starts units with: `systemctl` of `[instances.settings]`, or `systemctl`.
    fn helper(&self) -> PathBuf {
        self.instances
            .settings
            .get("systemctl")
            .and_then(TryAsRef::<str>::try_as_ref)
            .map_or_else(|| PathBuf::from("systemctl"), PathBuf::from)
    }

    /// Whose headers the portal believes and which: the proxy on `socket`, through `client_address_header` past the
    /// `trusted_proxies`, and the certificate in `certificate_header`.
    ///
    /// # Errors
    ///
    /// A message naming the setting and the entry refused, for an entry of `trusted_proxies` that is no address or network, `any`
    /// or a network of prefix 0, a header name that is none, or a `client_address_header` of `forwarded`.
    pub fn proxies(&self) -> Result<coqui_access_claims::forwarded::Proxies, String> {
        // The shared reader takes RFC 7239; the portal's setting names a header that lists bare addresses.
        if self
            .client_address_header
            .trim()
            .eq_ignore_ascii_case("forwarded")
        {
            return Err("client_address_header: `forwarded` is not read".to_owned());
        }
        let mut trust = coqui_access_claims::forwarded::ProxyTrust::default();
        trust.trusted.clone_from(&self.trusted_proxies);
        trust.address_header.clone_from(&self.client_address_header);
        trust.certificate_header = Some(self.certificate_header.clone());
        coqui_access_claims::forwarded::Proxies::new(&trust, &[]).map_err(|error| {
            let key = match error.key() {
                "trusted" => "trusted_proxies",
                "address_header" => "client_address_header",
                other => other,
            };
            match error.entry() {
                Some(entry) => format!("{key}: `{entry}`: {}", error.reason()),
                None => format!("{key}: {}", error.reason()),
            }
        })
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
mod tests;
