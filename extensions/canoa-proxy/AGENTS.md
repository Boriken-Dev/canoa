# `canoa-proxy` — API header

Header-file-style reference for `canoa-proxy`: a local proxy for Canoa, an extension whose `host_daemon` has the host run a loopback CONNECT proxy for as long as it runs, so it can be used without reading its source. It ships inside the package and is self-contained. Development documentation lives with the source at <https://github.com/Boriken-Dev/canoa>.

MSRV Rust 1.89. Version `0.0.0-alpha.0`, not published (`publish = false`). `#![forbid(unsafe_code)]`. Depends on `canoa` (feature `contribution`), `coqui-acp-api` and `data-encoding`.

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

/// What a host links: handed to `Registry::register_local`.
pub fn library(host: guatiao::library::Host) -> Option<LibraryParts>;   // ProxyExtension, ProxyDaemon

pub struct ProxyExtension;   // an `extension_contribution`, id "proxy": declares the daemon `proxy`, with a required need (`upstream_password`, a secret) for `upstream_password_secret` when it is set, which the first-start screen, the Setup needed page and `canoa setup` ask for, `required` from `[ext.proxy] required`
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
}
```

## The plan

The program is `[ext.proxy] program`, run with `args`, then `--listen 127.0.0.1:PORT` (0 when no `port`), and, when `upstream` is set, `--upstream HOST:PORT [--upstream-user USER]`. Its variables are the secrets `CANOA_PROXY_CREDENTIAL` (the credential, made once by the host at random) and, with an upstream, `CANOA_PROXY_UPSTREAM_PASSWORD`. It is ready when it writes `listening on 127.0.0.1:PORT`; it must end when its standard input does (the host closes it when it stops, and the system when the host dies).

While it is ready the host has in force:

- `HTTPS_PROXY = http://canoa:{secret:proxy_credential}@127.0.0.1:{port}` for every program the host starts (the secret is read when a program starts), and `NO_PROXY` set to `no_proxy` where nothing else sets it;
- `ext.proxy.endpoint = "127.0.0.1:PORT"`, `ext.proxy.user = "canoa"`, `ext.proxy.credential = { secret = "proxy_credential" }` (a reference the reader resolves with its own access to the store);
- `[network.routes.localproxy]`: the `manual` provider with `https_proxy = "127.0.0.1:PORT"`, `user = "canoa"`, `password_secret = "proxy_credential"`. It is not chosen: an account's `route` or `[network] route` names it.

## `server` (always built)

```rust
pub const USER: &str = "canoa";                   // the user name a client gives with the credential
pub struct Settings { pub credential: Option<String>, pub upstream: Option<Upstream> }   // Debug leaves the credential out; ::new(credential), .through(upstream)
pub struct Upstream { pub address: String, pub login: Option<(String, String)> }          // ::at(address), .logging_in(user, password)
pub struct Server;                                // a CONNECT proxy on loopback, ended on drop
impl Server { pub fn start(port: u16, settings: Settings) -> std::io::Result<Server>; pub fn port(&self) -> u16; }
```

It serves `CONNECT host:port` with a tunnel, direct or through the upstream proxy, to a request whose `Proxy-Authorization: Basic` is `canoa` with the credential (`407` otherwise; `405` for any other method; `502` when the target or the upstream refuses). It reads no certificate, changes no byte and keeps no log of what it carries.

`examples/standin.rs` is a program that runs it as a plan has it run: `--listen ADDR`, `--upstream`, `--upstream-user`, the credential and the upstream password from the two variables, the ready line on its standard output, and it ends with its standard input. `cargo build -p canoa-proxy --example standin`.
