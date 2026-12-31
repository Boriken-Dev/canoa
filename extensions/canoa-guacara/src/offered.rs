//! What a registry offers of Guácara's kind, as the host lists it: an id, a description and a schema of settings, with no provider
//! known by name.

use std::path::Path;
use std::sync::{Arc, LazyLock};

use canoa::brand::PROGRAM;
use canoa::secret_provider::ProviderInfo;
use guacara::InstanceSettings;
use guacara::guacara_api::{SecretProvider, SettingUse};
use guacara_link::Identity;
use guatiao::library::Registry;
use guatiao::library::kind::Offer;
use guatiao::schema::{SchemaRef, inline_refs};
use guatiao::value::Tag;
use guatiao::{FromValue, Map, ToValue, TryAsMut, TryAsRef, Value};

use crate::GuacaraSecrets;
use crate::vault::Lets;

/// What the id of each provider but those of [`PLAIN`] begins with in canoa.cfg, before its id in Guácara: Canoa has a `bitwarden` of
/// its own.
pub const PREFIX: &str = "guacara-";

/// The providers that keep their own id in canoa.cfg: the vaults every host has.
pub const PLAIN: [&str; 2] = ["file", "system"];

/// The mark of a setting that another entry's secret may be given for.
const FROM_SECRET: &str = "x-from-secret";

/// The settings an entry has here besides its provider's own: what is held back unless the person says otherwise. Each is `false` when
/// it is left out, and one that a provider has a setting called the same for is that provider's.
pub const SWITCHES: [Switch; 3] = [
    Switch {
        name: "use_sessions",
        title: "Use browser sessions too",
        description: "Items of kind session, such as a browser's sign-in, and items that do not say what they are can be used like any other secret of this vault. Whether an agent asks you first is what its permissions say, as for any secret: with full access it does not ask.",
        only_out: false,
    },
    Switch {
        name: "change_others",
        title: "Change items made elsewhere",
        description: "Items Canoa did not make can be replaced and removed from here too. Without it they are only read.",
        only_out: false,
    },
    Switch {
        name: "ask_for_agents",
        title: "Ask for programs an agent starts",
        description: "A command of Canoa's that an agent started may ask for this vault as well. What then stands between that agent and the vault is the question the other program puts to you, where it puts one.",
        only_out: true,
    },
];

/// One of [`SWITCHES`].
#[derive(Debug, Clone, Copy)]
#[non_exhaustive]
pub struct Switch {
    /// The setting's name in the entry.
    pub name: &'static str,
    /// Its name for people.
    pub title: &'static str,
    /// What it lets happen.
    pub description: &'static str,
    /// Whether it is only for a provider that [reaches out](Offered::reaches_out).
    only_out: bool,
}

impl Switch {
    fn field(&self) -> Map {
        let mut field = Map::new();
        field.set("type", "boolean");
        field.set("title", self.title);
        field.set("description", self.description);
        field.set("default", false);
        field
    }
}

/// One provider of the kind.
#[derive(Clone)]
pub struct Offered {
    registry: Arc<Registry>,
    provider: String,
    info: ProviderInfo,
    schema: Option<Value>,
    identity: Option<String>,
    /// The setting with the address of the machine it asks.
    address: Option<String>,
    /// The setting with the id of the machine it asks.
    machine: Option<String>,
    reaches_out: bool,
    /// Which of [`SWITCHES`] an entry of it has.
    switches: Vec<&'static str>,
}

impl core::fmt::Debug for Offered {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Offered")
            .field("id", &self.id())
            .finish_non_exhaustive()
    }
}

/// The providers this crate links: a sealed file, the system's store, Bitwarden and the vaults others share.
///
/// # Errors
///
/// Why one of them could not be registered.
pub fn built_in() -> Result<Arc<Registry>, String> {
    /// One for the whole program: a vault unlocked through it is found again by it.
    static BUILT_IN: LazyLock<Result<Arc<Registry>, String>> = LazyLock::new(linked);
    BUILT_IN.clone()
}

fn linked() -> Result<Arc<Registry>, String> {
    let mut registry = Registry::new(PROGRAM, env!("CARGO_PKG_VERSION"));
    for (name, library) in guacara_providers::all() {
        registry
            .register_local(name, library)
            .map_err(|error| format!("{name}: {error}"))?;
    }
    Ok(Arc::new(registry))
}

/// The providers of the kind in `registry` that can run here.
#[must_use]
pub fn offered(registry: &Arc<Registry>) -> Vec<Offered> {
    registry
        .offers::<dyn SecretProvider>()
        .filter(|offer| offer.available().is_ok())
        .map(|offer| Offered::new(Arc::clone(registry), &offer))
        .collect()
}

impl Offered {
    fn new(registry: Arc<Registry>, offer: &Offer<dyn SecretProvider>) -> Self {
        let declared = offer
            .config_schema()
            .and_then(|schema| inline_refs(schema).ok());
        let setting = |what: SettingUse| declared.as_ref().and_then(|schema| what.find(schema));
        let identity = setting(SettingUse::MachineIdentity);
        let address = setting(SettingUse::MachineAddress);
        let reaches_out = address.is_some();
        let its_own = |name: &str| {
            let read = declared.as_ref().and_then(SchemaRef::new);
            read.is_some_and(|read| read.fields().any(|field| field.key() == name))
        };
        let switches: Vec<Switch> = SWITCHES
            .into_iter()
            .filter(|each| (reaches_out || !each.only_out) && !its_own(each.name))
            .collect();
        Self {
            info: described(offer),
            reaches_out,
            schema: declared
                .as_ref()
                .map(|schema| shown(schema, identity.as_deref(), &switches)),
            switches: switches.iter().map(|each| each.name).collect(),
            identity,
            address,
            machine: setting(SettingUse::MachineId),
            provider: offer.id().to_owned(),
            registry,
        }
    }

    /// The id entries name it by.
    #[must_use]
    pub fn id(&self) -> String {
        if PLAIN.contains(&self.provider.as_str()) {
            return self.provider.clone();
        }
        format!("{PREFIX}{}", self.provider)
    }

    /// What it is and can do, as far as it says without settings.
    #[must_use]
    pub fn info(&self) -> &ProviderInfo {
        &self.info
    }

    /// The schema of its settings with no reference in it. A secret among them is marked as one another entry gives, and the
    /// setting [`Self::settled`] fills in is left out.
    #[must_use]
    // typed-boundary: free-form the provider writes its schema
    pub fn schema(&self) -> Option<&Value> {
        self.schema.as_ref()
    }

    /// Whether what it reads is another program's or another machine's, which may ask a person about this one.
    #[must_use]
    pub fn reaches_out(&self) -> bool {
        self.reaches_out
    }

    /// The setting a machine heard on the local network ([`nearby`](crate::nearby)) is suggested for, where the provider asks machines.
    #[must_use]
    pub fn address_setting(&self) -> Option<&str> {
        self.address.as_deref()
    }

    /// Whether `settings` lets a program that an agent started ask for this vault (`ask_for_agents` of [`SWITCHES`]).
    #[must_use]
    // typed-boundary: free-form the provider names its settings
    pub fn asks_for_agents(&self, settings: &Value) -> bool {
        let settings = TryAsRef::<Map>::try_as_ref(settings).cloned();
        let taken = settings.map(|mut settings| self.lets(&mut settings));
        matches!(taken, Some(Ok(lets)) if lets.ask_for_agents)
    }

    /// Takes the switches out of `settings`, which leaves the provider's own.
    fn lets(&self, settings: &mut Map) -> Result<Lets, String> {
        let mut on = |name: &str| {
            if !self.switches.contains(&name) {
                return Ok(false);
            }
            let said = settings.get(name).map(bool::from_value);
            settings.discard(name);
            match said {
                None => Ok(false),
                Some(Ok(on)) => Ok(on),
                Some(Err(_)) => Err(format!("the setting {name} is true or false")),
            }
        };
        Ok(Lets {
            sessions: on("use_sessions")?,
            others: on("change_others")?,
            ask_for_agents: on("ask_for_agents")?,
        })
    }

    /// The setting an entry leaves out and the host fills in, with its value: where this program keeps the key it is known by to the
    /// program or machine it asks, in `home`.
    #[must_use]
    pub fn settled(&self, home: &Path) -> Option<(&str, String)> {
        let setting = self.identity.as_deref()?;
        let file = home.join("guacara-identity.pem");
        Some((setting, file.to_string_lossy().into_owned()))
    }

    /// What the machine that `settings` names knows this program by, `sha256:...`, which is what it is let in by there. The key it
    /// stands for is made when it is not there, in `home` where the settings name no file. `None` where no machine is named.
    ///
    /// # Errors
    ///
    /// Why the key could not be read or made.
    // typed-boundary: free-form the provider names its settings
    pub fn known_as(&self, home: &Path, settings: &Value) -> Option<Result<String, String>> {
        let settings = TryAsRef::<Map>::try_as_ref(settings)?;
        let text = |name: &str| {
            let said = settings.get(name).map(String::from_value)?;
            said.ok().filter(|said| !said.is_empty())
        };
        text(self.machine.as_deref()?)?;
        let (setting, file) = self.settled(home)?;
        let file = text(setting).unwrap_or(file);
        let key = Identity::open_or_create(Path::new(&file));
        Some(match key {
            Ok(key) => Ok(key.peer_id().to_string()),
            Err(error) => Err(error.to_string()),
        })
    }

    /// The vault that `settings`, a map as an entry holds them, open. It is one for the whole program under `place`, which says whose
    /// entry it is: what is unlocked in it stays so for the next call with the same settings, and other settings or [`close`](crate::close)
    /// lock it. A server that knows its clients by an id is given one kept in `home`; with no `home` it is another each time.
    ///
    /// # Errors
    ///
    /// Why the settings are refused, without a value of theirs.
    // typed-boundary: free-form the provider names its settings
    pub fn open(
        &self,
        place: &str,
        home: Option<&Path>,
        settings: &Value,
    ) -> Result<GuacaraSecrets, String> {
        let (instance, lets) = self.read(settings)?;
        GuacaraSecrets::open(place, &self.registry, instance, home, &self.info, lets)
    }

    /// Whether an entry can have these `settings`. Opens nothing and keeps nothing.
    ///
    /// # Errors
    ///
    /// Why the settings are refused, without a value of theirs.
    // typed-boundary: free-form the provider names its settings
    pub fn check(&self, settings: &Value) -> Result<(), String> {
        let (instance, _) = self.read(settings)?;
        crate::vault::made(&self.registry, instance, None).map(drop)
    }

    // typed-boundary: free-form the provider names its settings
    fn read(&self, settings: &Value) -> Result<(InstanceSettings, Lets), String> {
        let mut settings = match TryAsRef::<Map>::try_as_ref(settings) {
            Some(settings) => settings.clone(),
            None if settings.tag() == Ok(Tag::GUATIAO_NULL) => Map::new(),
            None => return Err("the settings are not a table".to_owned()),
        };
        let lets = self.lets(&mut settings)?;
        let mut instance = InstanceSettings::default();
        self.provider.clone_into(&mut instance.provider);
        instance.settings = settings;
        Ok((instance, lets))
    }
}

/// What the provider says of itself, asked of one with no settings; one that needs some is taken to do everything, and refuses what it
/// does not when it is asked.
fn described(offer: &Offer<dyn SecretProvider>) -> ProviderInfo {
    let said = Map::new()
        .to_value()
        .ok()
        .and_then(|settings| offer.instantiate(&settings).ok())
        .and_then(|provider| provider.describe().ok());
    let mut info = ProviderInfo::new(match &said {
        Some(said) if !said.title.trim().is_empty() => said.title.as_str(),
        _ => offer.display_name(),
    });
    info.can_store = said.as_ref().is_none_or(|said| said.can_write);
    info.can_list = said.as_ref().is_none_or(|said| said.can_list);
    info.can_lock = said.as_ref().is_none_or(|said| said.can_lock);
    info.description = said.and_then(|said| said.description);
    info
}

/// `schema` as the host's form reads it.
// typed-boundary: free-form the provider writes its schema
fn shown(schema: &Value, without: Option<&str>, switches: &[Switch]) -> Value {
    let mut schema = schema.clone();
    let secrets: Vec<String> = SchemaRef::new(&schema)
        .map(|read| {
            let secret = read.fields().filter(|field| field.is_sensitive());
            secret.map(|field| field.key().to_owned()).collect()
        })
        .unwrap_or_default();
    let properties = TryAsMut::<Map>::try_as_mut(&mut schema)
        .and_then(|schema| schema.get_mut("properties"))
        .and_then(|properties| TryAsMut::<Map>::try_as_mut(properties));
    if let Some(properties) = properties {
        if let Some(without) = without {
            properties.discard(without);
        }
        for name in secrets {
            let field = properties.get_mut(name.as_str());
            if let Some(field) = field.and_then(|field| TryAsMut::<Map>::try_as_mut(field)) {
                field.set(FROM_SECRET, true);
            }
        }
        for switch in switches {
            properties.set(switch.name, switch.field());
        }
    }
    schema
}
