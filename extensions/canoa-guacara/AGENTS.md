# `canoa-guacara` — API header

Header-file-style reference for `canoa-guacara`: every provider of Guácara's kind `guacara_secrets` as a `secret_provider`, and the login of an account as an item of such a vault, so it can be used without reading its source. It ships inside the package and is self-contained. Development documentation lives with the source at <https://github.com/Boriken-Dev/canoa>.

MSRV Rust 1.89. Version `0.0.0-alpha.0`, not published (`publish = false`). No Cargo features. `#![forbid(unsafe_code)]`. Depends on `canoa` (features `network`, `secret`), `coqui-acp-api`, `guamo`, `guatiao`, `ureq`, `guacara` (features `http`, `installation`, `near`), `guacara-link` (`web`, `serial`) and `guacara-providers` (`file`, `system`, `bitwarden`, `remote`).

## Exports

```rust
pub const PREFIX: &str = "guacara-";         // before a provider's own id, in canoa.cfg: guacara-bitwarden, guacara-remote
pub const PLAIN: [&str; 2];                  // file and system, which keep their own id
pub const SPANISH: &[(&str, &str)];          // the Spanish words of its settings, descriptions and refusals

pub const SWITCHES: [Switch; 3];              // use_sessions, change_others, ask_for_agents: false when left out; last one only where `reaches_out`
pub struct Switch { pub name, pub title, pub description: &'static str }     // non_exhaustive

pub fn built_in() -> Result<Arc<Registry>, String>;           // the providers linked here; one registry for the program
pub fn offered(registry: &Arc<Registry>) -> Vec<Offered>;     // the kind's providers in any registry, those that can run here

pub struct Offered;                          // Clone, Debug
impl Offered {
    pub fn id(&self) -> String;
    pub fn info(&self) -> &ProviderInfo;     // asked of one with no settings; one that needs some is taken to do everything
    pub fn schema(&self) -> Option<&Value>;  // its settings, references inlined; a secret is marked `x-from-secret`; without the one `settled` names
    pub fn reaches_out(&self) -> bool;       // it reads what another program or machine shares, which may ask a person
    pub fn address_setting(&self) -> Option<&str>;  // the setting a `Nearby` is suggested for; `Some` where `reaches_out`
    pub fn asks_for_agents(&self, settings: &Value) -> bool;          // the entry lets a program an agent started ask: the host's to look at
    pub fn settled(&self, home: &Path) -> Option<(&str, String)>;     // the setting an entry leaves to the host: the file of the key it is known by
    pub fn known_as(&self, home: &Path, settings: &Value) -> Option<Result<String, String>>;  // `sha256:...`, by which the machine the settings name lets this program in; makes the key
    pub fn check(&self, settings: &Value) -> Result<(), String>;      // refused settings say why, never their value; opens and keeps nothing
    pub fn open(&self, place: &str, home: Option<&Path>, settings: &Value) -> Result<GuacaraSecrets, String>;   // `place`: whose entry it is, one vault for each
}
pub fn close(place: &str);                   // lets go of the vault opened there, which locks it: an entry that was removed
pub struct GuacaraSecrets;                   // the `secret_provider`; Clone, Debug
impl GuacaraSecrets {                        // the login of an account, in the form Guácara's API header gives ("The login of an account")
    pub fn login(&self, item: &str) -> Result<Option<Login>, Trouble>;     // None: no such item
    pub fn keep_login(&self, item: &str, login: &Login, hold: Option<&Secret<String>>) -> Result<String, Trouble>;   // the new revision; every field at once, over the state `login.revision` names, or a new item when that is empty; else Conflict
    pub fn forget_login(&self, item: &str, hold: Option<&Secret<String>>) -> Result<(), Trouble>;   // not having it is no error
    pub fn can_hold(&self) -> bool;
    pub fn hold(&self, holding: Holding, wait: Duration) -> Result<Held, Trouble>;     // take, extend, end or see holds; look at `Held::outcome` for Waiting, Missing, Conflict
    pub fn watch(&self, items: Vec<Known>, wait: Duration) -> Result<Vec<News>, Trouble>;   // blocks until an item is at another revision, or `wait` passed
}
pub struct Login { pub revision: String, pub title, pub kind, pub expires_at, pub username: Option<String>, pub needs_sign_in: bool, pub uses_at_once: Option<u64>, pub parts: BTreeMap<String, Secret<String>> }   // non_exhaustive; Default, Clone; Debug names the parts and no value
pub enum Trouble { Locked(String), Unreachable(String), Waiting(String), Conflict, Failed(String) }   // non_exhaustive; Error; no text holds a value
pub mod hold;                                // Guácara's words of a hold and a watch: Holding, HoldAct, HoldPurpose, Held, Holder, Known, News, Outcome

pub fn nearby(wait: Duration) -> Result<Vec<Nearby>, String>;   // who says on the local network (mDNS) that they share vaults; listens for `wait` and blocks
pub struct Nearby { pub name: String, pub at: Vec<SocketAddr> }  // non_exhaustive; Clone, Debug, Eq
impl Nearby {
    pub fn new(name: &str, at: Vec<SocketAddr>) -> Self;         // the name cut to one line of 64 characters
    pub fn address(&self) -> Option<String>;                     // `tcp://HOST:PORT`, as an entry takes it
    pub fn is_at(&self, address: &str) -> bool;                  // whether an entry's address is this machine's, by address or name, and port
}
```

## Behaviour

- **What is held back is the entry's to let**: `SWITCHES` are in the schema of every provider, are taken out before its own settings reach it, and are named by the refusal each one ends. One a provider has a setting called the same for is that provider's.
- **No provider is known by name here.** What a host must know comes from the provider: its schema, `ProviderInfo`, and the `SettingUse` of a setting.
- **A name** is an item's id, or `item#field`; without a field it is the item's main one. In an id `#` is written `%23`, and `%23` and `%25` as `%2523` and `%2525`, as `names` lists them; any other `%` is itself.
- **`get`**: an item that is not there is `Held::none`; a field that is not there, one that holds bytes, a name several items have, an item of kind `session` (good on the computer that made it alone) and one with no kind, without `use_sessions`, are `BAD_VALUE`; a vault that is locked or unreachable is `GONE`. No message holds a value.
- **`names`**: the items the host made are `names`; every other is in `others`, with its title and public user name. Sessions and items with no kind are left out without `use_sessions`. Never a value.
- **A login**: `kind` is the item's public `login_kind` and its kind is then `login`; with none the item is of kind `token` with the program's mark, as `put` makes one. `expires_at`, `state`, `username` and `uses_at_once` are public fields; every other field is a part, by the name the program that signs in gives it, a public mark of a program apart. An item with a `login_kind` is left out of `names`.
- **`put`** makes an item of kind `token` with the secret in the field `token` and a public field called after the program (`canoa`), which says the item is the host's; it replaces the value of such an item. An item without that mark is refused by `put` and `forget`, as is a `put` to one field; with `change_others` they are changed, in the item's main field when none is named, and removed. A field alone is never forgotten. A vault that only reads is `UNSUPPORTED`. A change by somebody else between the look and the write is `BUSY`.
- **The network is `canoa::network::current()`** at each exchange: the host's proxy, its sign-in there and the certificates it trusts. A link to another machine (`guacara-remote`: `tcp`, `ws`, `wss`, `webtransport`, `serial`) is dialled directly and goes through no proxy.
- **One device**: a server that knows its clients by an id is given the one in `guacara-installation` of `home`, made the first time; a setting that names one wins.
- **Nobody is asked.** A call never opens a prompt or a window; the program or machine at the other end of `guacara-remote` may ask its own person. `unlock` with a secret gives it to the vault (`BAD_VALUE` when it is not the one); without one, for a vault the system unlocks in a window of its own, it shows that window and waits at most 120 s.
- **A vault that is not made yet** (a sealed file with `create`) is `Lock::not_made`: `unlock` with a secret runs its action `set_up`. One whose action asks for more than one password is locked and takes none.
- **A second step to sign in** is not carried: it is `GONE`, naming an API key.
- **What is unlocked stays so for the program**, not for the instance: one library for each `place`, closed when that place is opened with other settings or by `close`; the 32 used last. Guácara's cache is off: how long a value is kept is the entry's to say.
- A value another program gives for one call alone comes with an end of 1 s, since a host takes 0 for one that has ended.

## Gotchas

- What `nearby` hears is what anybody on the network says, and holds no id: suggest it, never connect by it. No test calls it.
- The tests use the memory provider, a dev-dependency feature of `guacara-providers`. Never open `system` or a `guacara-remote` with no address in one: those are the person's own (`GUACARA_NO_REAL_STORE=1` closes the first).
- `guacara.cfg` is the Guácara app's and is not read.
