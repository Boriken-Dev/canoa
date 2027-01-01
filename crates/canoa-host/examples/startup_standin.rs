//! A route and a secret store that answer or stay blocked, for the startup tests.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "a test fixture names what it uses from std"
)]

use batey_net::http::HttpRequest;
use batey_net::route::{
    Checked, LeaseStatus, LeaseVariable, NetworkRoute, OpenRequest, Reach, RouteInfo, RouteLease,
    Trust, Urls,
};
use canoa::reach::HostReach;
use canoa::secret_provider::{
    Held, Keeping, Lock, Named, Names, ProviderInfo, SecretProvider, Unlocking,
};
use coqui_acp_api::ProcessSpawner;
use coqui_acp_api::guatiao::library::{Object, ProviderError};
use coqui_acp_api::guatiao::{self, FromValue, Provider, Schema, ToValue};

#[derive(Clone, Default, FromValue, Schema, ToValue)]
#[map(crate = ::coqui_acp_api::guatiao, default)]
struct Settings {
    started: Option<String>,
    /// A file written when a route is about to be made, which then waits for the file `made` names.
    making: Option<String>,
    made: Option<String>,
    hang: bool,
    release: Option<String>,
    proxy: Option<String>,
    fail_until: Option<String>,
    attempts: Option<String>,
    secret_file: Option<String>,
    fetch: Option<String>,
}

impl Settings {
    fn note_attempt(&self) {
        if let Some(path) = &self.attempts {
            use std::io::Write as _;
            if let Ok(mut file) = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(path)
            {
                let _ = writeln!(file, "1");
            }
        }
    }

    fn answer(&self) -> Result<(), ProviderError> {
        self.note_attempt();
        if let Some(path) = &self.started {
            std::fs::write(path, b"called")
                .map_err(|error| canoa::status::internal(error.to_string()))?;
        }
        while self
            .release
            .as_ref()
            .is_some_and(|path| !std::path::Path::new(path).exists())
        {
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        if self.hang {
            loop {
                std::thread::park();
            }
        }
        if let Some(path) = &self.fail_until
            && !std::path::Path::new(path).exists()
        {
            return Err(canoa::status::unavailable("vpn is not up"));
        }
        Ok(())
    }
}

#[derive(Provider)]
#[provider(NetworkRoute, id = "startup_route", config = Settings, crate = ::coqui_acp_api::guatiao)]
struct Route(Settings);

impl From<Settings> for Route {
    fn from(settings: Settings) -> Self {
        if let (Some(making), Some(made)) = (&settings.making, &settings.made) {
            let _ = std::fs::write(making, b"making");
            while !std::path::Path::new(made).exists() {
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
        }
        Self(settings)
    }
}

impl NetworkRoute for Route {
    fn describe(&self) -> Result<RouteInfo, ProviderError> {
        Ok(RouteInfo::new("Startup test route"))
    }

    fn check(&self, _: OpenRequest) -> Result<Checked, ProviderError> {
        Ok(Checked::ok())
    }

    fn open(&self, _: OpenRequest) -> Result<Object<dyn RouteLease>, ProviderError> {
        self.0.answer()?;
        Ok(Lease(self.0.proxy.clone()).into_object())
    }
}

struct Lease(Option<String>);

impl RouteLease for Lease {
    fn reach(&self) -> Result<Reach, ProviderError> {
        Ok(match &self.0 {
            Some(proxy) => Reach::proxy(proxy.clone()),
            None => Reach::direct(),
        })
    }

    fn variables(&self, _: Urls) -> Result<Vec<LeaseVariable>, ProviderError> {
        Ok(Vec::new())
    }

    fn trust(&self) -> Result<Option<Trust>, ProviderError> {
        Ok(None)
    }

    fn status(&self) -> Result<LeaseStatus, ProviderError> {
        Ok(LeaseStatus::new("Startup test route open"))
    }
}

#[derive(Provider)]
#[provider(SecretProvider, id = "startup_vault", config = Settings, crate = ::coqui_acp_api::guatiao)]
struct Vault(Settings);

impl From<Settings> for Vault {
    fn from(settings: Settings) -> Self {
        Self(settings)
    }
}

impl SecretProvider for Vault {
    fn describe(&self) -> Result<ProviderInfo, ProviderError> {
        let mut info = ProviderInfo::new("Startup test store");
        info.can_lock = true;
        Ok(info)
    }

    fn names(
        &self,
        _: Object<dyn ProcessSpawner>,
        _: &dyn HostReach,
    ) -> Result<Names, ProviderError> {
        Err(canoa::status::unsupported("the stand-in lists nothing"))
    }

    fn get(
        &self,
        _: Named,
        _: Object<dyn ProcessSpawner>,
        reach: &dyn HostReach,
    ) -> Result<Held, ProviderError> {
        self.0.answer()?;
        if let Some(url) = &self.0.fetch {
            reach.fetch(HttpRequest::new("GET", url.clone()))?;
        }
        if let Some(path) = &self.0.secret_file {
            match std::fs::read_to_string(path) {
                Ok(text) => return Ok(Held::of(text.trim())),
                // A locked store may answer that it holds nothing rather than fail.
                Err(_) => return Ok(Held::none()),
            }
        }
        Ok(Held::none())
    }

    fn put(
        &self,
        _: Keeping,
        _: Object<dyn ProcessSpawner>,
        _: &dyn HostReach,
    ) -> Result<(), ProviderError> {
        Err(canoa::status::unsupported("the stand-in keeps nothing"))
    }

    fn forget(
        &self,
        _: Named,
        _: Object<dyn ProcessSpawner>,
        _: &dyn HostReach,
    ) -> Result<(), ProviderError> {
        Err(canoa::status::unsupported("the stand-in keeps nothing"))
    }

    fn lock(
        &self,
        _: Object<dyn ProcessSpawner>,
        _: &dyn HostReach,
    ) -> Result<Lock, ProviderError> {
        self.0.answer()?;
        if let Some(path) = &self.0.secret_file
            && !std::path::Path::new(path).exists()
        {
            return Ok(Lock::locked("the store is locked", true));
        }
        Ok(Lock::unlocked())
    }

    fn unlock(
        &self,
        request: Unlocking,
        _: Object<dyn ProcessSpawner>,
        _: &dyn HostReach,
    ) -> Result<(), ProviderError> {
        if let Some(path) = &self.0.secret_file {
            let value = request
                .secret
                .as_ref()
                .map_or("unlocked-secret", |secret| secret.expose().as_str());
            std::fs::write(path, value)
                .map_err(|error| canoa::status::internal(error.to_string()))?;
            return Ok(());
        }
        Ok(())
    }
}

/// The same store as one of Guácara's vaults, which is what can keep the logins of accounts and the passwords of routes.
mod logins {
    use coqui_acp_api::guatiao::library::ProviderError;
    use coqui_acp_api::guatiao::{Provider, Value};
    use guacara::guacara_api::{
        Answer as _, Fetch, Field, FieldInfo, Host, ItemInfo, Lock, Looked, Looking, Outcome,
        ProviderInfo, Read, Reading, SecretProvider, Stating, Unlocked, Unlocking,
    };

    use super::Settings;

    const LOCKED: &str = "the store is locked";
    const FIELD: &str = "value";
    const REVISION: &str = "1";

    #[derive(Provider)]
    #[provider(SecretProvider, id = "startup_logins", name = "Startup test vault", config = Settings, crate = ::coqui_acp_api::guatiao)]
    pub(super) struct Logins(Settings);

    impl From<Settings> for Logins {
        fn from(settings: Settings) -> Self {
            Self(settings)
        }
    }

    impl Logins {
        /// What every item holds, or how the call ends without it.
        fn held(&self) -> Result<String, (Outcome, &'static str)> {
            match &self.0.secret_file {
                Some(path) => std::fs::read_to_string(path)
                    .map(|text| text.trim().to_owned())
                    .map_err(|_| (Outcome::Locked, LOCKED)),
                None => Err((Outcome::Missing, "the store has no such item")),
            }
        }
    }

    impl SecretProvider for Logins {
        fn describe(&self) -> Result<ProviderInfo, ProviderError> {
            let mut info = ProviderInfo::new("Startup test vault");
            info.can_lock = true;
            info.can_look = true;
            Ok(info)
        }

        fn state(&self, _: Stating, _: &dyn Host) -> Result<Lock, ProviderError> {
            self.0.answer()?;
            Ok(match self.held() {
                Err((Outcome::Locked, why)) => Lock::locked(why, true),
                _ => Lock::unlocked(),
            })
        }

        fn unlock(&self, request: Unlocking, _: &dyn Host) -> Result<Value, ProviderError> {
            if let (Some(path), Some(secret)) = (&self.0.secret_file, &request.secret) {
                std::fs::write(path, secret.expose().as_str())
                    .map_err(|error| canoa::status::internal(error.to_string()))?;
            }
            Unlocked::done(Lock::unlocked()).to_answer()
        }

        fn look(&self, request: Looking, _: &dyn Host) -> Result<Looked, ProviderError> {
            self.0.answer()?;
            Ok(match self.held() {
                Ok(_) => {
                    let mut item = ItemInfo::new(request.item, "token");
                    item.fields.push(FieldInfo::new(FIELD, "password"));
                    item.revision = Some(REVISION.to_owned());
                    Looked::of(item)
                }
                Err((outcome, why)) => Looked::not(outcome, why),
            })
        }

        fn read(&self, _: Reading, host: &dyn Host) -> Result<Value, ProviderError> {
            self.0.answer()?;
            if let Some(url) = &self.0.fetch {
                let mut fetch = Fetch::new("GET", url.clone());
                fetch.allow_http = true;
                host.fetch(fetch)?;
            }
            let read = match self.held() {
                Ok(text) => {
                    let mut read = Read::of(vec![Field::new(FIELD, text)]);
                    read.revision = Some(REVISION.to_owned());
                    read
                }
                Err((outcome, why)) => Read::not(outcome, why),
            };
            read.to_answer()
        }
    }
}
use logins::Logins;

guatiao::providers!(Route, Vault, Logins);
