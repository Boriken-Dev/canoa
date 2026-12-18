# `canoa-proxy` — API header

Header-file-style reference for `canoa-proxy`: a local proxy for Canoa, an extension whose `host_daemon` has the host run a loopback CONNECT proxy for as long as it runs, so it can be used without reading its source. It ships inside the package and is self-contained. Development documentation lives with the source at <https://github.com/Boriken-Dev/canoa>.

MSRV Rust 1.89. Version `0.0.0-alpha.0`, not published (`publish = false`). `#![forbid(unsafe_code)]`. Depends on `canoa` (features `contribution`, `session-service`, `settings-section` and `local-authority`, whose `canoa::local_authority::LocalAuthority` is the authority below), `coqui-acp-api`, `guatiao` and `guatiao-intake` (the identity form), `data-encoding`, `serde_json`, `rustls` (the `ring` provider), `rustls-native-certs`, `p12-keystore` (PKCS#12, pure Rust), `pkcs8` (an encrypted PEM key) and `x509-parser` (the certificate's subject and end date).

What a host loads is `library` (below). The host runs the daemon once its libraries are loaded and what it needs is in place; the person turns it off with `[host.disabled] extension_contribution = ["proxy"]`.

## Exports

```rust
pub const LIBRARY: &str = "canoa-proxy";                     // the name `library` is registered under
pub const ID: &str = "proxy";                                // the extension's id (the key of `[ext.proxy]`) and its daemon's provider and name
pub const DAEMON: &str = "proxy_daemon";                    // the daemon provider's id
pub const CREDENTIAL: &str = "proxy_credential";             // the id of the secret the host makes for the proxy's credential
pub const DEFAULT_PROGRAM: &str = "canoa-proxy";             // what the plan runs when `[ext.proxy] program` is not set
pub const ROUTE: &str = "localproxy";                        // the route the host's own traffic reaches the proxy by
pub const CREDENTIAL_VARIABLE: &str = "CANOA_PROXY_CREDENTIAL";
pub const UPSTREAM_PASSWORD_VARIABLE: &str = "CANOA_PROXY_UPSTREAM_PASSWORD";
pub const READY_LINE: &str = "listening on 127.0.0.1:{port}"; // what the program says on its standard output once it listens
pub const AUTHORITY: &str = "proxy_authority";                // the id of the secret the host makes once for the authority (only while identities are set)
pub const AUTHORITY_VARIABLE: &str = "CANOA_PROXY_AUTHORITY";
pub fn identity_variable(n: usize) -> String;                  // CANOA_PROXY_IDENTITY_{n}: the path of a file the host wrote with the text of the n-th identity's secret
pub fn identity_password_variable(n: usize) -> String;         // CANOA_PROXY_IDENTITY_PASSWORD_{n}

/// What a host links: handed to `Registry::register_local`.
pub fn library(host: guatiao::library::Host) -> Option<LibraryParts>;   // ProxyExtension, ProxyDaemon, ProxyService, ProxySection

pub struct ProxyExtension;   // an `extension_contribution`, id "proxy": declares the daemon `proxy`, with a required need (`upstream_password`, a secret) for `upstream_password_secret` when it is set, which the first-start screen, the Setup needed page and `canoa setup` ask for, `required` from `[ext.proxy] required`; and one more, `identity_N` (with `identity_N_password`), for each of `identities`
pub struct ProxyDaemon;      // a `host_daemon`, id "proxy_daemon": the plan below

pub struct ProxySettings {   // `[ext.proxy]`, from the person's files; an unknown key is refused by name
    pub enabled: bool,                           // default false: until it is true the extension declares no daemon, no need and publishes nothing, so a default host runs no proxy
    pub program: Option<String>,                 // a command; `DEFAULT_PROGRAM` when none
    pub args: Vec<String>,                       // first arguments
    pub port: Option<u16>,                       // on loopback; a free one when none
    pub upstream: Option<String>,                // `host:port` of the proxy its tunnels go through; none goes straight out
    pub upstream_user: Option<String>,
    pub upstream_password_secret: Option<String>,// a secret id of the host's store; the daemon stays stopped until the store holds it
    pub required: bool,                          // the host waits for it (at most `[host] daemon_wait_seconds`) before it serves
    pub no_proxy: Vec<String>,                   // `NO_PROXY` when the person's environment has none; `127.0.0.1,localhost` when empty
    pub identities: Vec<IdentitySettings>,       // client identities (below); none by default
    pub trust_dir: Option<String>,               // where the files programs trust are written while identities are set; `<home>/<brand folder>/proxy` of this computer when none
}

pub struct IdentitySettings {
    pub name: Option<String>,                    // the name the Settings section knows it by (1 to 32 of a-z, 0-9, _, . and -, each used once); an entry written by hand has none
    pub hosts: Vec<String>,                      // a name, `*.name` (the name and what is under it) or an address, on any port; at least one
    pub identity_secret: String,                 // a secret id of the host's store: PEM (chain and key, the key encrypted or not) or a PKCS#12 file as base64
    pub password_secret: Option<String>,         // a secret id: the file's or the key's password; none for a file without one (an empty password is a password)
}
```

## The plan

The program is `[ext.proxy] program`, run with `args`, then `--listen 127.0.0.1:PORT` (0 when no `port`), and, when `upstream` is set, `--upstream HOST:PORT [--upstream-user USER]`. Its variables are the secrets `CANOA_PROXY_CREDENTIAL` (the credential, made once by the host at random) and, with an upstream, `CANOA_PROXY_UPSTREAM_PASSWORD`. It is ready when it writes `listening on 127.0.0.1:PORT`; it must end when its standard input does (the host closes it when it stops, and the system when the host dies).

While it is ready the host has in force:

- `HTTPS_PROXY = http://canoa:{secret:proxy_credential}@127.0.0.1:{port}` for every program the host starts (the secret is read when a program starts), and `NO_PROXY` set to `no_proxy` where nothing else sets it;
- with identities set, the files programs trust (see "Client identities"): `SSL_CERT_FILE`, `REQUESTS_CA_BUNDLE`, `CURL_CA_BUNDLE`, `GIT_SSL_CAINFO`, `PIP_CERT`, `CARGO_HTTP_CAINFO` and `NPM_CONFIG_CAFILE` name `{trust_dir}/proxy-roots.pem` (the system's roots and the authority's certificate) and `NODE_EXTRA_CA_CERTS` names `{trust_dir}/proxy-ca.pem` (the authority's certificate alone), for every program;
- `ext.proxy.endpoint = "127.0.0.1:PORT"`, `ext.proxy.user = "canoa"`, `ext.proxy.credential = { secret = "proxy_credential" }` (a reference the reader resolves with its own access to the store);
- `[network.routes.localproxy]`: the `manual` provider with `https_proxy = "127.0.0.1:PORT"`, `user = "canoa"`, `password_secret = "proxy_credential"`. It is not chosen: an account's `route` or `[network] route` names it.

## Client identities

`[ext.proxy] identities` gives the proxy a certificate and key to present to services that ask for a client certificate, which a program that cannot hold one then reaches through it. **For the hosts an identity names, and only those, the proxy reads the traffic**: it answers the CONNECT with TLS from a certificate of its own authority, makes the service's TLS itself (directly or through the upstream) presenting the identity, verifying the service against the system's roots, and carries the decrypted bytes between the two. Every other host is the blind tunnel below, byte for byte. It keeps no log and writes nothing of what it carries. ALPN on both sides is `http/1.1`, so a client that offers only `h2` cannot use a listed host.

- **The authority** is limited by a critical name constraint to the listed hosts. Its key (ECDSA P-256, which every TLS stack reads, Schannel included) is derived from the secret `proxy_authority`, which the host makes once at random in its store, so the key and name are the same at every start and a program that trusts it keeps trusting it (the certificate is signed afresh each start); the key is never written anywhere, and a certificate for a host is made when a program first connects to it (30 days, remade a day before it ends).
- **The plan** adds `--trust-dir DIR` and, for each identity in order, `--present HOST,HOST...`, with `CANOA_PROXY_IDENTITY_n` as a `secret_files` entry (a variable holding the path of a private file the host writes and removes, so an identity of any size reaches the program), `CANOA_PROXY_IDENTITY_PASSWORD_n` and `CANOA_PROXY_AUTHORITY` as secret references; the secret `proxy_authority` is in `generate`. The program writes `proxy-ca.pem` and `proxy-roots.pem` to the folder before it says it is ready.
- **Needs**: each identity is a required need of the daemon, `identity_N` (the secret `identity_secret`) and, with a password, `identity_N_password`, so the first-start screen, Setup needed and `canoa setup` ask for them and the daemon stays stopped until the store holds them. The identity need asks for a file (`Need::asking_file`): the first-start screen and Setup needed, in the app and in the browser, pick it with a button and show its name and size, and `canoa setup proxy.identity_N --file PATH` gives it from the command line; a PEM file is kept as its text and a PKCS#12 file as base64. A paste of either into the text field still works (a one-line paste of PEM, whose line breaks are lost, is read).
- **Files**: `Identity::load(text, password)` reads PEM (a `CERTIFICATE` chain and one `PRIVATE KEY`, `RSA PRIVATE KEY`, `EC PRIVATE KEY` or `ENCRYPTED PRIVATE KEY`) or base64 of a PKCS#12 file (AES-256/HMAC-SHA-256 or the older triple-DES and RC2 forms), of any size, with any password including an empty one. The leaf is the certificate the key belongs to, the rest of the chain follows by issuer; certificates that do not link are dropped.
- **The Settings section.** `ProxySection` (provider `proxy_section`, section `proxy`, group `App`) is a collection over the control methods of `ProxyService` (provider `proxy_service`, service `proxy`, which gives a session no tools and is never offered), so it works with no window: `proxy/list` (`{identities: [{name, kind: "identity", state, details, settings: {hosts}}], kinds: [{id: "identity", title, description, schema, form, inputs}]}`), `proxy/add` and `proxy/edit` (`{name, kind, hosts}`; the row is one entry of `[ext.proxy] identities` written through `ServiceHost::set_ext_config`, every other member of the table left as it is), `proxy/remove` (the row and, afterwards, its two secrets), `proxy/test` (`{ok, message}` with the subject and end date, or `{ok: false, problem}`) and `proxy/input`. The kind's inputs are the identity file (`identity`, a file of the person's own device, required: its bytes in base64, kept as the file's text when it is text and as base64 when it is not) and the `password` (confidential, only when the file has one), which reach the host apart from the row's values through `settings/section_input` and are kept as the secrets `proxy_identity_NAME` and `proxy_identity_NAME_password` (`identities::identity_secret`, `password_secret`; the row names the password's only once it was given). A file that needs a password is kept and waits for it; a file that is no identity is refused with its cause (`no private key`, `cannot be read`), a password that does not open the kept file is refused, and no refusal, listing or answer holds the file, the key or the password. `state` is `waiting for its file`, `waiting for its password`, `ready`, `expired: its certificate ends DATE` or the cause the identity cannot be used; `details` name the hosts, the secret, `Subject ...` and `Ends YYYY-MM-DD`, and that the proxy is off while `enabled` is false. An entry written by hand is listed as `canoa_cfg_N` and is changed in canoa.cfg. `Identity::summary()` is `Summary {subject, issuer, not_before, not_after, expired}` of the leaf. A file replaced while the proxy runs is read at its next start.
- **Refusals name the cause** and never quote the file or password: `IdentityError::{Unreadable, WrongPassword, NoPrivateKey, NoCertificate, KeyMismatch, Unsupported}`. A program that cannot use an identity says so on its standard error and answers a CONNECT to that identity's hosts with `502` and the cause (`the client identity for HOST cannot be used: the identity's password is wrong`), carrying every other host as usual; a PEM key with OpenSSL's own encryption (`Proc-Type: 4,ENCRYPTED`) is `Unsupported`: convert it to an `ENCRYPTED PRIVATE KEY`.

```rust
// canoa_proxy::identity
pub struct Identity;   // Debug shows only the number of certificates
impl Identity {
    pub fn load(text: &str, password: &str) -> Result<Identity, IdentityError>;        // PEM, or base64 of PKCS#12
    pub fn from_pkcs12(file: &[u8], password: &str) -> Result<Identity, IdentityError>;
    pub fn from_pem(text: &str, password: &str) -> Result<Identity, IdentityError>;
    pub fn chain(&self) -> &[CertificateDer<'static>];                                  // leaf first
    pub fn client_config(&self, roots: RootCertStore) -> Result<ClientConfig, String>;  // ALPN http/1.1
    pub fn summary(&self) -> Result<Summary, IdentityError>;                            // the leaf's subject, issuer, first and last day (YYYY-MM-DD, UTC) and whether it is expired now
}
// canoa_proxy::authority
pub struct Authority;  // ::derive(secret: &[u8], hosts: &[String]) -> Result<Authority, String>: the same one for the same secret and hosts
impl Authority {
    pub fn certificate_pem(&self) -> &str;
    pub fn with_system_roots(&self) -> String;                                          // the authority first, then every system root
    pub fn write_trust_files(&self, dir: &Path) -> io::Result<TrustFiles>;             // ONLY_FILE, ROOTS_FILE, each replaced whole
    pub fn answer(&self, host: &str) -> Result<Arc<ServerConfig>, String>;
}
```

## `server` (always built)

```rust
pub const USER: &str = "canoa";                   // the user name a client gives with the credential
pub struct Settings { pub credential: Option<String>, pub upstream: Option<Upstream> }   // Debug leaves the credential out; ::new(credential), .through(upstream), .presenting(hosts, identity), .refusing(hosts, why), .signing_with(authority), .trusting(root)
pub struct Upstream { pub address: String, pub login: Option<(String, String)> }          // ::at(address), .logging_in(user, password)
pub struct Server;                                // a CONNECT proxy on loopback, ended on drop
impl Server { pub fn start(port: u16, settings: Settings) -> std::io::Result<Server>; pub fn port(&self) -> u16; }
```

It serves `CONNECT host:port` with a tunnel, direct or through the upstream proxy, to a request whose `Proxy-Authorization: Basic` is `canoa` with the credential (`407` otherwise; `405` for any other method; `502` when the target or the upstream refuses). For a host `presenting` names it is the TLS-ending proxy above (`Server::start` refuses a `presenting` with no `signing_with`; `refusing` answers `502` with the cause; `trusting` adds a root for the services). For every other host it reads no certificate, changes no byte and keeps no log of what it carries.

`examples/standin.rs` is a program that runs it as a plan has it run: `--listen ADDR`, `--upstream`, `--upstream-user`, `--trust-dir DIR`, `--present HOSTS` (repeated), `--service-root FILE` (a PEM file of roots to trust for the services besides the system's), the credential, the upstream password, the identities and the authority from their variables, the ready line on its standard output, and it ends with its standard input. `cargo build -p canoa-proxy --example standin`.
