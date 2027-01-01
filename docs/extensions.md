# Extensions that run a process

An installed extension's recorded digest applies when its library is named by another host
configuration entry, and when an entry's source reads a file or folder inside its recorded
folder, however the entry writes the path and whatever else it says. If the check fails, {{ name }}
names the extension and the file it refused. A library you name independently of the Store has no recorded digest. On Windows
and Linux the loader verifies the native image it maps against the recorded file digest or
verified tree member. On other platforms the check precedes loading by path.

This is one chapter of [Writing an extension](writing_extensions.md).

An extension is a library that offers providers. Beside them it can give the host data ([What extensions give the host](configuration.md#what-extensions-give-the-host):
variables, default and enforced settings, shared values, services) and it can have the host **run a process** for as long as the host
runs. That is a **daemon**: the extension says what to run, and the host starts it, watches it, restarts it when it fails and ends it
when the host ends. A process cannot be started by a provider (a provider's work ends with its call), so the host owns it, as it
owns an agent's.

## What a daemon is

An extension declares it in its contribution, with a provider of the `host_daemon` kind that plans it:

| The extension says | The host does |
| --- | --- |
| a daemon `NAME` planned by provider `P`, with its **needs** | asks `P` for the plan every time it starts the process; keeps the daemon stopped, with the first unmet need as the reason, until every need is met, and starts it by itself when they are |
| the plan's program, arguments, variables and working folder | starts the program as you, in a process group of its own (a job object on Windows), with its standard input a pipe nothing writes |
| how the host knows it is ready (`immediately`, a TCP port, a line it writes, an HTTP path) | waits for it, at most the plan's `timeout_seconds` (ten by default), and takes the port it announced |
| what it **publishes** | puts it in force while the process is ready, as a layer of its own, and takes it out the moment the process is not |
| when to start it again (`backoff_ms`, `max`) | restarts it by that backoff after a failure, and warns each time with the wait; at `max` failures in a row it stays down with the reason |
| `stop_seconds` | when the host ends, closes the process's input, sends a termination signal to its group where the system has one, waits that long, then ends the whole tree |
| `required = true` | waits for it to be ready before the host serves, at most `[host] daemon_wait_seconds` (30); a daemon stopped by an unmet need is not waited for |

A program that wants to end with the host reads its standard input and ends when it does: the host closes it when it stops, and the
system closes it when the host dies, so no daemon outlives its host by more than the moment it takes to read the end of its input. On
Windows the job object ends the tree as well, whatever the program does.

What a plan publishes is a contribution like any other, with two additions: `{port}` in any text is the port the process announced, and
a variable's value may be a **secret**, written as the id of a secret of the host's store (`secret`) or as text with `{secret:ID}` in it
(`template`). A secret is read when a program starts, from the host's store, and it is never in a layer, in {{ config_file }}, in a
log or in a report: the report of an agent's profile shows `{secret:ID}` where the value will be. A variable whose secret the store does
not hold is left out and the log says which.

A credential the process and the programs share is made by the host: the plan lists the ids in `generate`, and the host makes each at
random once, in its store, before the first start. The plan hands it to the process as a variable whose value is that secret.

To keep a daemon off, turn its extension off as any provider: `[host.disabled]` with `extension_contribution = ["ID"]`.

## An example: one local proxy for everything

`canoa-proxy` is the example. It runs a small proxy on loopback, once for the host, and every program and provider uses it.

```toml
[ext.proxy]
enabled = true                   # off unless you turn it on: a host that was not asked for a proxy runs none
program = "canoa-proxy"          # any program that takes --listen ADDR and says "listening on 127.0.0.1:PORT"
upstream = "proxy.corp:8080"     # optional: the tunnels go through this proxy
upstream_user = "svc"
upstream_password_secret = "corp_proxy_password"   # the daemon stays stopped until the host's store holds this secret
required = false
```

- The proxy asks for a credential, which the host made at random the first time it started it: `proxy_credential`, kept in the host's
  secret store and handed to the program in `CANOA_PROXY_CREDENTIAL`.
- While it is ready, every program the host starts has `HTTPS_PROXY=http://canoa:CREDENTIAL@127.0.0.1:PORT` and, if nothing sets one,
  `NO_PROXY=127.0.0.1,localhost`. A program that names its own proxy keeps it, and so does one you gave a `NO_PROXY`.
- Providers and scripts read `ext.proxy.endpoint` (`127.0.0.1:PORT`) and `ext.proxy.credential` (`{ secret = "proxy_credential" }`: a
  reference they resolve with their own access to the store).
- The host's own traffic can use it too: the route `localproxy` (`[network.routes.localproxy]`, the `manual` provider with the
  password as the secret `proxy_credential`) exists while the proxy is ready. It is not chosen for you: name it in an account's `route`
  or in `[network] route`.
- If the proxy is not ready (stopped by the upstream password it needs, restarting, down), none of this is in force, and the rest of the
  host behaves as if the extension were not there.

A route reads a password from the host's store with `password_secret` in place of `password_env`: the password is never in
{{ config_file }} or in a variable of the host's own.

### A client certificate through the proxy

Some services ask for a client certificate, and a program that cannot hold one cannot reach them. The local proxy can present one for
it. Give it the identity (a PKCS#12 file or PEM) as a secret of the host's store, and the hosts that ask:

```toml
[ext.proxy]
enabled = true
identities = [
  { hosts = ["api.corp.example", "*.mtls.example"], identity_secret = "corp_identity", password_secret = "corp_identity_password" },
  { hosts = ["10.1.2.3"], identity_secret = "lab_identity" },   # a file with no password needs no password secret
]
trust_dir = "C:/Users/me/proxy"   # optional: where the files programs are told to trust are written
```

- **Settings lists them.** The Local proxy page of Settings, in the app and in the browser, lists each identity with its hosts, the
  secret its file is kept as and, once it opens, the certificate's subject and end date (never the key or the password). Add one
  there with its hosts and pick the file from your own device, give the password if it has one, check it and remove it; each is a row
  of `identities` in `{{ config_file }}` with a `name`, and its file and password are the secrets `proxy_identity_NAME` and
  `proxy_identity_NAME_password`. An entry you wrote by hand is listed too and changed in the file. The page works on the host
  the app is connected to, so nothing is uploaded anywhere else, and the proxy itself must be on (`enabled = true`).
- **The proxy reads the traffic of those hosts, and only those.** For a listed host it answers with TLS of its own, from a certificate
  signed by an authority made for this host once (the secret `proxy_authority`, kept in the store, from which its ECDSA P-256 key is made), and makes the service's TLS
  itself with your identity, checking the service against the system's roots. It holds that traffic in the clear while it carries it,
  keeps no copy and no log, and every other host passes through byte for byte. A program that pins the certificate of a listed host
  will refuse the one it is given, and one that speaks only HTTP/2 cannot use a listed host.
- **The programs trust the authority, and only for those hosts.** While an identity is set, `SSL_CERT_FILE`, `REQUESTS_CA_BUNDLE`,
  `CURL_CA_BUNDLE` (and `GIT_SSL_CAINFO`, `PIP_CERT`, `CARGO_HTTP_CAINFO`, `NPM_CONFIG_CAFILE`) name a file of the system's roots with
  the authority's certificate, and `NODE_EXTRA_CA_CERTS` the certificate alone. The authority is limited by its own certificate to
  the hosts you listed, so what trusts it cannot be shown a certificate for any other host. It is never added to the operating
  system's store.
- **The identity is a need.** Each one is asked for on the first-start screen, in Setup needed and by `canoa setup` (the daemon stays
  stopped until the store holds it): pick the file (a PKCS#12 file, or a PEM file with the chain and the key; the key may be
  encrypted, with its password as the other secret) with the button the screen shows, in the app and in the browser alike, or give it
  to `{{ program }} setup NEED --file PATH`. Pasting a PKCS#12 file as its base64 or the PEM text still works. A file of any size is
  read, with any password or none.
- **A refusal says why.** An identity the proxy cannot use (a wrong password, no private key, a key that is not the certificate's, an
  algorithm it does not read) is said on its standard error, and a program that asks for one of its hosts is answered `502` with the
  cause, while every other host works as before.

## What must be in place first: setup

A need is how an extension (or {{ name }}) says "this cannot start until that exists": a setting of {{ config_file }}, a secret in the
host's store, a secret store to unlock, an account to sign in. An extension states the needs of a daemon on its declaration and
its own on its contribution; {{ name }} states the ones it has (a locked secret store). The host asks again whenever the files, the
secret store, an account or a daemon changes (it is told, it does not poll), and a need the person met by hand disappears by itself.

What a need blocks stays stopped, with the need as the reason, and nothing unrelated waits: a session does not wait on a proxy that
is not marked required. The person answers in whichever way is at hand, and every way shows the same data:

- **The first start**, a screen like the one a new computer shows: a page for each owner, each need drawn from its own schema and
  form, a secret typed in a password field. A person who would rather do it later leaves it, and what waits stays stopped.
- **Setup needed**, a banner on the home page and a page with the same fields, and a row in Settings, About.
- **`{{ program }} setup`**, which lists what is not in place and exits 1 while something that cannot run without it is missing,
  `{{ program }} setup NEED` to answer one (a secret is typed with no echo or read as a line of standard input) and `{{ program }} setup --skip NEED`.
- **`{{ program }} serve`** prints its entries and `{"ready": true}` first, then starts the setup watcher, which prints `{"setup": {"phase": ..., "unmet": [...]}}` (when something is unmet) and logs each unmet need once,
  so a host with no screen says what it waits for without blocking startup on a slow secret store; the web app of the host answers the same way as the window does.

A need that is not `required` may be left alone (`[setup] skipped`); `[setup] done = true` records that the first start is over.
The host also fires the `setup_changed` event, so a phone or a mail notifier can say "Setup needed: the upstream proxy's
password" (see Notifications in {{ config_file }}).

A secret goes from the field to the host over the same sealed link as everything else, into the host's secret store, and no
further: it is not written to {{ config_file }}, echoed back, logged or put in an error. A key may answer needs only when it holds
`services.setup`; the window's own link and the page of the host's own web server hold it, and any other key learns only that a
need exists and what it is called.

## Writing one

- Declare the daemon in `contribute` with `DaemonDecl::new(NAME, PROVIDER)`, with `.needing(Need::secret(...))` for what must be in
  place and `.required()` when the host should wait.
- Serve the `host_daemon` kind: `plan(request)` answers a `DaemonPlan` from the person's `[ext.ID]`. Read the settings with a typed
  struct, and build what you publish from typed structs too; the host fills `{port}` in every text of it.
- State what the extension as a whole needs with `Contribution::needs` and what a daemon needs on its declaration. Give a need its
  `schema` and `form` (`Need::asking`) when one line of text is not what it asks for: the first-start screen, the page and
  `{{ program }} setup` all draw from them, so the extension draws nothing. A secret that is a file (an identity, a key) says so with
  `Need::asking_file()`, and the screens then offer to pick one beside the field that takes text.
- Nothing in a plan is a UI: a command line or a terminal setup can answer a need the same way a window does.
- The kind is data, so a library written in Python or JavaScript can serve it, with the SDKs' `ExtensionContribution` and `HostDaemon`
  (below).

### From Python or JavaScript

Both SDKs have a base class for each of the two kinds, so an extension writes small methods and builds its answer from typed helpers,
never from hand-made dictionaries. Each method is asked the request (`os`, `arch` and the person's `[ext.ID]` table as `settings`; a
daemon's also its `name`) and answers one part:

| `ExtensionContribution` (`extension` is the key of `[ext.ID]`, `title` its name) | answers |
| --- | --- |
| `env` | `EnvOp`s: `set`, `set_default`, `prepend`, `append` (the value is a path list), `remove`, `from_secret`, `from_template` (`fromSecret`, `fromTemplate` in JavaScript), each with an optional `scope` and `places` |
| `defaults`, `enforced`, `shared` | tables merged like a {{ config_file }} layer below and above the person's own, and values other providers read under `[ext.ID]`; `nested("a.b", value)` writes one at a dotted path |
| `services`, `daemons`, `needs` | `ServiceDecl`s, `DaemonDecl`s and `Need`s (`Need.setting`, `secret`, `unlock`, `sign_in`, `route`) |

| `HostDaemon` (named by `id=` in Python, `static id` in JavaScript, the string a `DaemonDecl` gives as its `provider`) | answers |
| --- | --- |
| `program` (required), `args`, `env`, `working_dir` | what to run |
| `ready` | `Ready.immediately()`, `tcp(port)`, `on_line(text)` (`line` in JavaScript) with `{port}` in it, or `http(port, path)` |
| `restart`, `stop_seconds` | `Restart.standard()`, `never()`, `by([ms], max)` and how long it has to end |
| `generate` | the ids of secrets the host makes at random once; hand one to the process with `EnvOp.from_secret` |
| `secret_files` | secrets handed over as files: `{ variable, secret }`; the host writes the secret to a file only you can read, sets `variable` to its path and removes it when the process ends, for a secret too large for a variable |
| `publishes` | a `Contribution` in force only while the process is ready; `{port}` in any text is the port it announced |

Override `contribution(request)` or `build(request)` to answer the whole of it at once. `examples/providers/python/beacon` and
`examples/providers/js/beacon` contribute a variable and keep a daemon; `crates/canoa-host/tests/script_providers.rs` loads each
through the host and checks that the variable reaches the program the daemon runs and that what it publishes is in force.

`extensions/canoa-proxy/AGENTS.md` lists everything the crate exports, and `crates/canoa/AGENTS.md` the kind's models.

## Reaching files and the network through the host

An extension that reads a file or calls a service does it through the host and not through its own process, so it follows what the person
configured: the environment a session runs in, the route of the account or session the call is made for, the proxy and the client
certificate that route names, and the addresses the extension declared. Every slot that works is lent a **`host_reach`** for the length of
the call; a script's SDK keeps it for the call, so `host()` (this computer), `env()` (the session's environment) and `http` need no argument.
A place is a name in `[host.environments]`, `here`, or the scope's default; HTTP leaves by the scope's route and is never sent directly when that
route does not open (`route: ...`). An HTTP body is bytes, and a reply's status is an answer, not an error. What a reach hands out ends with
the call.

Rust providers use `ReachPath` and `ReachClient` from `canoa::reach` with the `reach` feature. For explicit requests and replies, use `batey_net::http`. The route and egress kinds are in `batey_net::route` and `batey_net::egress`.

```rust
use canoa::reach::{HostReach, HttpReplyExt, ReachClient, ReachPath};
use coqui_acp_api::guatiao::library::ProviderError;

fn refresh(reach: &dyn HostReach) -> Result<(), ProviderError> {
    let cache = ReachPath::in_scope(reach, "/var/cache/example").join("list.json");
    if !cache.exists()? {
        let client = ReachClient::new(reach).header("Accept", "application/json").timeout_ms(10_000);
        let reply = client.get("https://example.org/list.json")?.require_ok()?;
        cache.write(&reply.body.0)?; // folders above it are made, the write is atomic
    }
    Ok(())
}
```

Python, with `pathapi` paths and a client over the host's network:

```python
from canoa_sdk import env, http

cache = env().path("/var/cache/example/list.json")
if not cache.exists():
    with http.client() as client:
        cache.write_bytes(client.request("GET", "https://example.org/list.json").read())
```

JavaScript, synchronously:

```js
import { env, http } from './sdk/index.js';

const cache = env().path('/var/cache/example/list.json');
if (!cache.exists()) cache.writeBytes(http.get('https://example.org/list.json').bytes());
```

A vendor's client for an account type (`sdk_provider`) is lent HTTP to that account's address instead, with the credential and the answer
limit applied by the host: the SDKs' `LentClient` wraps it (`get`, `post_json`, `post_bytes`, `post_multipart`, with a `Multipart` builder; a
body and a reply are bytes, and a reply names its content type), and Rust's `HttpRequest::post_bytes` and `Multipart` do the same. A reply
read as it arrives (`stream`, `stream_json`, Rust's `LentHttp::stream`) hands out its status and headers first and its body a chunk at a
time, under the same address, credential, network and time, with the byte limit counted across the chunks.

## Searching more knowledge: a knowledge provider

The knowledge tools an agent searches with ({{ name }}'s `kb_search`, `kb_list`, `kb_read`) search the files the person's overlays ship. An extension adds somewhere else to look (a wiki, a ticket system, a documentation site) by serving the **`kb_provider`** kind. It is data like the others, so a library in Rust, Python or JavaScript can serve it; nothing in {{ name }} names a wiki.

A provider says what it is, answers a search, and, when it can, reads what a hit names:

| Slot | Answers |
| --- | --- |
| `describe` | an id (1 to 32 lower-case letters, digits and `_`), a title, a help line, the overlays it covers (none: it is global) and whether it reads |
| `search(query, limit, overlays)` | hits: a `title`, the `text` that matched, a `reference` the agent cites or opens it by, and a `score` from 0 to 1 that is comparable with other providers' scores; an optional note |
| `read(reference)` | the document a reference names: a `title` and its `text` (leave it out and the provider searches only) |

```python
class Wiki(KbProvider):
    provider = "wiki"
    title = "Team wiki"
    overlays = ["team"]            # only connections that apply the overlay `team` search it; leave it empty for every connection

    def find(self, query, limit, overlays):
        return [Hit("Deploys", "How a release is deployed ...", "wiki/deploys", 0.9)]

    def document(self, reference):
        return Document("Deploys", "The whole page ...")
```

What the agent sees is one search: {{ name }} asks the index of the overlays and every provider the connection may use, all at once, and answers the passages as always plus the providers it asked and one list of hits, best first, each naming its provider. When the person chose a model to order results, it orders that list. A provider that errors or does not answer within 15 seconds is left out of that answer with its reason, and the search still answers. An agent reads a hit with `kb_provider_read`, by the provider and the reference the hit gave; that tool is offered only when a provider it may use reads. A provider reaches the world through the host's reach (`host()`, `http`), so its requests leave by the person's own route.

**Who may search a provider.** A provider tied to overlays is searched only by a connection whose profile applies at least one of them, and is told which; a global one is searched by every connection that has knowledge. Settings, Knowledge search lists the providers the host loaded and the overlays each is searched for, and {{ program }} can try one without an agent: `kb/test` with `role` `provider` searches it (`query`) or reads a `reference`; Settings has a query field and a Try button on each. A search waits for a provider `[host.kb] provider_seconds` seconds (default 15) and leaves out one that has not answered.

`examples/providers/python/knowledge` and `examples/providers/js/knowledge` each serve a global provider that reads and one tied to an overlay, over a fixed corpus, and `crates/canoa-host/tests/script_providers.rs` loads them through the host. `crates/canoa/AGENTS.md` lists the kind's models and `extensions/canoa-kb/AGENTS.md` what the tools answer.

## A Settings section with a list of rows

A section that manages things one by one (mailboxes, accounts) says so with `collection` in its description, and the application draws
the list, the button that adds a row, each row's check and Remove, with the one list every such section shares; the extension writes no
interface. The collection names the control methods of a session service as `SERVICE/METHOD`: `list` (asked with nothing, answers an
object with the rows under the member `items` names and the kinds a row may be of under the member `kinds` names), `add` (asked with
`name`, the kind under `kind_member` and the values of that kind's form), `remove` and the optional `test` (each asked with the row's
`name`; `test` answers `ok` with a `message`, or a `problem`) and the optional `input`. A kind of row may list `inputs` (each with an `id`, a `title`, a `control` of `file` or `secret`, optional `detail` and `required`): a `file` is a file of the person's own device (the computer or phone the application runs on, not the host's) and a `secret` is typed with no echo. The application draws them in place in the row's form, writes the row first, and then hands each input to the host (`settings/section_input`), which asks `input` with the row's `name`, `kind`, the input's `id`, its `value` (a file's bytes in base64, or the text) and the `request` it verified (the key and the link): an input is never part of the row's settings, so it is in no write of them, and one the section refuses stays on the form for another try. Each kind carries a guatiao schema and a guatiao-intake form, so an
add that offers several backends shows the form of the one the person picks, and a refusal or a check's answer is shown in the
row or the form in the service's own words. The words (`add_label`, `empty`, `empty_help`, `kind_label`, `test_label`,
`remove_note`) go through the same `texts` table as the rest of the section.

```rust
let mut info = SectionInfo::new("mail", "Mail");
info.collection = Some(Collection::new("mail/accounts", "mail/add", "mail/remove", "accounts", "backends", "backend"));
```

A script extension sets `collection` on its `SettingsSection` class to the same object (`collection = {"list": "mail/accounts", ...}`).

## Speaking the person's language

A page an extension owns (a Settings section, the form that adds a mailbox) is drawn from its description, so its words are the
extension's, and it ships them in the languages it speaks. Write the description in English, then give the description a table beside it:
for each language, the English text and what says it there. The table needs no key and no field type, and an extension written
outside this repository ships its languages the same way as one inside it.

```rust
info.texts = Some(Texts::from([(
    "es".to_owned(),
    texts::language(&[("Mail", "Correo"), ("Server", "Servidor"), ("Add mailbox", "Agregar buzón")]),
)]));
```

The application asks the host for the language the person reads (the setting `[appearance] language`, or the system's), the host
answers every section with the texts the table has a word for replaced, and a text with no word, or a language with no table, stays
English. The tag is matched whole first (`es-PR`), then by its language (`es`). Only what a person reads is replaced: titles and
descriptions of a schema, the placeholders and units of a form, the titles of a form's sections, the choices of an enum, and a
section's title, help, search words and the words of its list. Ids, member names and defaults are never touched.

What a service's control method answers (a state, a message, a refusal) is the method's own text: the application adds `language`
to the parameters of the methods a section's list names, and the method answers in it with the same `texts::say`. A form that comes
from another extension (the mail backends' add forms) carries that extension's own table (`BackendInfo::texts`) and the service that
lists it applies it. Write a test that every text of the description has a word in each language you ship, as
`extensions/canoa-microsoft-mail/src/texts.rs` does, so a new field cannot be left in English by mistake.

A table key may name a value in braces (`Remove {model}`) for a text the extension builds around a name or a size, and a text of several sentences is said by the word of each sentence. A service or a layer that answers control methods of its own namespace (`secrets/*`, `mail/*`) is answered in the language a call names by the host's tables, with the extension's table among them, and still receives the `language` member, so it may word a refusal that carries a value itself.

A script extension sets `texts` on its `SettingsSection` class in the same shape (`texts = {"es": {"Mail": "Correo"}}`).

The other descriptions an extension gives the host (an account kind's sign-in form, a notifier's or a history store's settings, a Store type's source, a speech provider) reach the person through other control methods, and the host words them in the language the application names (`language`) from one table per crate: a Rust extension ships a list of `(English, Spanish)` pairs beside its providers (`SPANISH`) and the host's `bundled.rs` merges it with the others. A text two tables say differently is a test failure, and a test of the host fails for any text a person reads in what the host describes that no table has a word for, so a new field cannot be left in English by mistake. Programs and servers word out what they say themselves (a vendor's accounts from another repository, a model's description, an agent's own modes), and those stay as they send them.

