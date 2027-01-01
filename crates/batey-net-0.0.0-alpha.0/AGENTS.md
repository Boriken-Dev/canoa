# `batey-net` — API header

Header-file-style reference for the `batey-net` crate, so it can be used without reading its source. It ships inside the package and is
self-contained. Development documentation lives with the source at <https://github.com/Boriken-Dev/batey>.

- MSRV 1.89, edition 2024. Features, off by default: `client` (coqui-syshttp, ureq), `routes` (`client`, guatiao-intake), and `pac`,
  `negotiate`, `pkcs11`, which turn on coqui-syshttp's of that name. Without any, it builds for `wasm32-unknown-unknown`.
- No `unsafe` (`forbid`). No process-wide state: which `Network` is the program's own is the program's to keep. `client` logs a
  request's method, host and status at debug level, and never a URL, a header or a body.

## Requests (`http`, `egress`)

```rust
pub struct Header { name: String, value: Secret<String> }            // Header::new(name, value)
pub struct HttpRequest { method, url, headers, body: Option<Bytes>, body_length: Option<u64>, connect_timeout_ms, read_timeout_ms,
    deadline_ms, max_redirects: u32, max_reply_bytes: Option<u64>, decode: bool }                 // HttpRequest::new(method, url)
pub struct HttpHead { status: u16, reason: String, headers: Vec<Header>, url: String }            // HttpHead::new(status, reason, url)
pub struct HttpReply { head: HttpHead, body: Bytes }                 // HttpReply::new(head, body)
pub mod word { TIMEOUT, CONNECT, TLS, PROXY, ROUTE, TOO_LARGE, INVALID, IO; ALL /* the first six */ }
pub fn failure(word: &str, message: &str) -> ProviderError           // "word: message"

kind reach_exchange: write(&[u8]) -> u64, finish() -> HttpHead, read(&mut [u8], wait_ms) -> i64 /* 0 none yet, -1 ended */, cancel()
kind egress: describe() -> EgressInfo { id, title, route }, fetch(HttpRequest) -> HttpReply, begin(HttpRequest) -> reach_exchange
```

- A 404 is a reply. No redirect is followed unless `max_redirects` says so, and then only for `GET`, `HEAD` and `OPTIONS`;
  `Authorization`, `Cookie` and `Proxy-Authorization` go to no other origin.
- A user name or password in `url` is never sent.

## Routes (`route`, `settings`)

```rust
kind network_route: describe() -> RouteInfo, check(OpenRequest) -> Checked, open(OpenRequest) -> route_lease, discover() -> FoundRoutes
kind route_lease: reach() -> Reach, variables(Urls) -> Vec<LeaseVariable>, trust() -> Option<Trust>, status() -> LeaseStatus
pub struct Reach { via: Via /* System, Direct, Proxy, Pac */, http_proxy, https_proxy, all_proxy, pac, user, password, no_proxy,
    negotiate, client_certificate, ca_file, git_tls }                // Reach::system(), direct(), proxy(text)
pub fn Reach::settings(&self) -> Result<NetworkSettings, NetworkError>
```

`git_tls` is `system` or `git`, is checked by `settings` and left out of what it gives: it is for a host that starts git.

## A network (`network`, `client`, `exchange`; feature `client`)

```rust
pub fn Network::system() -> Network
pub fn Network::new(&NetworkSettings) -> Result<Network, NetworkError>
pub fn Network::from_reach(&Reach) -> Result<Network, NetworkError>
pub fn Network::with(Resolver, TlsBuilder) -> Network
pub fn Network::pinned(ca_pem, client) / unverified(client) -> Result<Network, NetworkError>
pub fn Network::refused(reason) -> Network                           // refuses every request; a program gets a proxy nothing listens at
pub fn Network::dialing_by(self, ask: impl Fn() -> Option<Resolver> + Send + Sync + 'static) -> Network   // asked at each connection
pub fn Network::revoke(&self); is_revoked(&self); refusal(&self); resolver(&self); goes_direct(&self, url)
pub fn Network::agent(&self, ureq::config::Config) -> Result<ureq::Agent, NetworkError>
pub fn Network::login_agent(&self, config, OriginAuth) -> Result<LoginAgent, NetworkError>
pub fn Network::tunnel(&self, url) -> Result<Option<Connection>, NetworkError>                    // None: direct, open it yourself
pub fn Network::secure_tunnel(&self, url) / secure_tunnel_as(&self, url, thumbprint) -> Result<SecureConnection, NetworkError>
pub fn Network::client_identities(&self) -> Vec<ClientIdentity>
pub fn Network::child_variables(&self, &[String]) -> Vec<(String, String)>; try_child_variables; variables_for

pub type client::Gate<'a> = &'a dyn Fn(&Url) -> Result<(), ProviderError>;     // asked for the address and for each redirect
pub fn client::fetch(&Network, HttpRequest, limit: u64 /* 0: none */, Option<Gate>) -> Result<HttpReply, ProviderError>
pub fn client::send(&Network, &HttpRequest, Outgoing, Option<Gate>) -> Result<Reply, ProviderError>
pub fn exchange::begin(Arc<Network>, HttpRequest, Option<OwnGate>) -> Result<Exchange, ProviderError>   // Exchange: reach_exchange
```

- `max_reply_bytes` of the request is the caller's to turn into `limit`: a host may have a smaller one of its own.
- `Exchange` has a thread of its own, and dropping it cancels the request.

## Built-in routes (`routes`; feature `routes`)

`SystemRoute`, `DirectRoute`, `ManualRoute`, `PacRoute`: providers of `network_route` with the ids `system`, `direct`, `manual`, `pac`,
each with its `…Settings`. `Lease`, `judge`, `tls` and `absolute` are what a route of a host's own is written with.
