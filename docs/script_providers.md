# Providers written as scripts

Most of what {{ name }} offers a person is a **provider** of a kind: a secret provider, a profile item, a catalog generator, a page of Settings,
a tab of the panel, a Store type, a speech engine, an agent's description. A provider does not have to be Rust. It can be a few lines of
JavaScript or Python that subclass a base class of the {{ name }} SDK, and the same files run on Windows, Linux and macOS with nothing to build.
A script is shared between hosts as the files it is.

| Kind | What it is | JavaScript and Python base classes |
| --- | --- | --- |
| `agent_vendor` | who an agent is and how {{ name }} shows it | `AgentVendor` |
| `usage_reader` | how an agent's quota is read | `UsageReader`, `UsageReading` |
| `store_extension`, `program_store`, `model_store` | a Store type, a program the Store installs, and the models it lists | `StoreExtension`, `ProgramStore`, `ModelStore` |
| `secret_provider` | somewhere a secret comes from; a provider that holds its secrets behind a password also answers `lock` and `unlock` (both optional), and any may answer `discover` with the instances it finds on this computer (optional) | `SecretProvider`, `FormSecretProvider`, `SystemStoreSecretProvider` |
| `profile_item` | one thing a profile may set | `ProfileItem`, `SettingProfileItem`, `EnvProfileItem`, `NetworkProfileItem` |
| `content_source` | a file or a folder by URI, for the schemes it serves (read-only) | `ContentSource` |
| `catalog_generator` | what makes a catalog from what a source holds | `CatalogGenerator` |
| `settings_section` | a page, or a group on a page, of Settings | `SettingsSection` |
| `notifier` | somewhere a notice about what happened on the host is sent | `Notifier` |
| `panel_tab` | a tab in the bottom or right panel | `PanelTab`, `TerminalPanelTab`, `LogPanelTab`, `PagePanelTab`, `SurfacePanelTab` |
| `file_viewer` | a way to show a file of some type in the Files surface | `FileViewer`, `SurfaceViewer`, `PageViewer` |
| `telemetry_exporter` | somewhere the host's traces, metrics and events go | `TelemetryExporter` |
| `speech_provider`, `speech_output` | dictation and a voice | `SpeechProvider`, `SpeechOutput` |
| `account_speech` | the speech-to-text services the accounts of some kinds can call | `AccountSpeech` |
| `extension_contribution`, `host_daemon` | what an extension gives the host besides providers (variables, settings, shared values, services, needs) and a process the host keeps for it | `ExtensionContribution`, `HostDaemon` |
| `canoa_account_provider` | an account kind, how a person signs in to make one, and how it renews, reports its plan and lists its models, with the host's reach lent to each of those | `AccountProvider` |

The classes after the first of each row mirror what {{ name }} carries: subclass one to change a few words, or read it as the example.
The SDK is in `bindings/js/canoa-sdk` (plain ES modules with `.d.ts` files, so TypeScript works too) and `bindings/python/canoa-sdk`; each
has an `AGENTS.md` with the whole API, and `examples/providers` has a library of each language that serves four kinds.

## What runs it

**JavaScript is built in.** {{ name }} carries QuickJS, so a script in JavaScript needs no installed runtime, on any platform it runs on.
**Python is optional**: a Guatiao source for Python (`guatiao_source_py`) loads a library written in Python for a person who has Python,
which the Store's Programs list installs. Nothing {{ name }} ships depends on it.

A script has no files, network or programs of its own. It is handed what it may use, and [Writing an extension](writing_extensions.md) says where each part fits:

- a **spawner**, for a secret provider, a catalog generator, a program store and a speech engine: it starts a program as the person
  (`spawn`) and, for a catalog generator, reads a file anywhere the person's account can (`readFile` in JavaScript, `read_file` in Python,
  by an absolute path). Every program a script runs starts through it, and the script destroys it when the call ends.
- **tools**, for a program store: a checked download and a safe unpack.
- a **reach**, the last argument of every slot a provider answers after `describe`: the host's own view of what it lets a library reach
  (programs, terminals and files of this computer or of an environment, and HTTP through the route the call's scope selected), lent for
  the call only. The Python and JavaScript SDKs keep it for the call, so a slot need not name it (`generate(self, request, spawner, host)`;
  one that does name it, `generate(self, request, spawner, host, reach)`, is handed it too), and `host()`, `env()` and `canoa_sdk.http`
  (in JavaScript `host()`, `env()`, `http` and `fetch`) use it.

### Files, programs and the network from Python

Inside a slot, `canoa_sdk.host()` is this computer and `canoa_sdk.env(name)` an environment ({{ name }}'s `[host.environments]`; with no
name, the one the session runs in), each a [`hostctl`](https://github.com/jose-pr/hostctl) host: `path()` is a
[`pathapi`](https://github.com/jose-pr/pathlib-next) path (`read_text`, `write_bytes`, `iterdir`, `open`, `mkdir`, `unlink`, `rename`, ...),
`run()` is `subprocess.run`'s shape (a list is a program and its arguments, `input`, `cwd`, `env`, `timeout`, `check`), `spawn()` starts a
program you read from and write to (on a terminal with `terminal=True` where the place has one), and `info()` says what the place is.

```python
from canoa_sdk import CatalogGenerator, env, fields_json, http

class Listing(CatalogGenerator):
    generator = "listing"
    title = "A listing"
    types = ["skills"]
    reads = "absent"

    def generate(self, request, spawner, host):
        spawner.destroy(); host.destroy()
        file = env().path(fields_json(request)["path"])        # the session's environment
        if file.is_file():
            return file.read_text(encoding="utf-8")
        with http.client() as client:                          # through the host's network
            return client.request("GET", fields_json(request)["mirror"]).read().decode()
```

`http.client()` is `pathapi`'s `HTTPClient` and `http.syshttp_client()` and `http.fetch()` are `syshttp`'s, each over a transport that sends
through the host: the route the call's scope selected (the host's network, an account's route, a session's), the proxy and the client
certificates the person configured, and never a direct request when that route does not open. `http.use_as_default()` sets the variables
(`SYSHTTP_DEFAULT_TRANSPORT`, `PATHAPI_HTTP_TRANSPORT`) that make a client built with no transport use it, for code that builds its own;
nothing sets them unless you call it. Python's own `urllib`, `socket` and `open()` stay as they are: only what you write against these
reaches through the host.

Everything these hand out belongs to the call: use a path, a program or a response inside the slot that made it, and close what you
open. Called where no slot is running (at import, or on a thread the provider started), they raise `RuntimeError`.

**Installing the libraries.** They are extras of the SDK and are not bundled: `{{ name }}` runs the person's Python, which must see
`hostctl` and `pathapi` (`pip install "canoa-sdk[host]"`) and, for the `syshttp` client, `syshttp` (`"canoa-sdk[http]"`). A guatiao source for
Python puts the folders named in its `paths` on `sys.path`, and under `isolation = "isolated"` sees only the standard library and those
folders, so install into a folder (`pip install --target DIR "canoa-sdk[host,http]"`) and list `DIR` in `paths`, or let the source inherit the
installation's packages. A provider that does not use them loads without them; the call that needs one says which extra is missing.

### Files, programs and the network from JavaScript

The JavaScript SDK offers the same, synchronously and with no package to install. `host()` is this computer and `env(name)` an environment
({{ name }}'s `[host.environments]`; with no name, the one the session runs in); each has `path()` (a `Path` in `pathapi`'s shape and
camel case: `readText`, `writeBytes`, `iterdir`, `glob`, `open`, `mkdir`, `rename`, `copy`, ..., POSIX or Windows by the place),
`run()` (a list is a program and its arguments, a string a script of the place's shell; `input`, `cwd`, `env`, `timeout`, `check`, `text`),
`spawn()` (a `Process` you read from and write to; on a terminal with `terminal: true` where the place has one) and `info()`.

```js
import { CatalogGenerator, fieldsOf, release } from './sdk/content.js';
import { env } from './sdk/host.js';
import { http } from './sdk/http.js';

export class Listing extends CatalogGenerator {
  static generator = 'listing';
  static title = 'A listing';
  static types = ['skills'];
  static reads = 'absent';

  generate(request, spawner, content) {
    release(spawner);
    release(content);
    const fields = fieldsOf(request);
    const file = env().path(fields.path);                  // the session's environment
    if (file.isFile()) return file.readText();
    return http.get(fields.mirror).text();                 // through the host's network
  }
}
```

`http.request(method, url, init)` (and `get`, `post`, and `open` for a body you write as it goes) answers the reply whole, or as it comes with
`stream: true`; `fetch(url, init)` is the standard's shape over it, for ported code. Both leave by the route the call's scope selected, with
the proxy and client certificates the person configured, and never directly when that route does not open. The SDK follows the redirects of a
`GET`, `HEAD` or `OPTIONS` itself (dropping `Authorization` and `Cookie` when the host changes) and decodes `gzip` and `deflate`. There is
no `await` inside a slot: a promise cannot be a slot's answer, and QuickJS runs promise reactions only after the outermost call returns, so
`fetch` answers a promise that is already settled and `http` answers the reply. QuickJS has no `URL`, `fetch`, `setTimeout` or `zlib`; importing
the SDK's `index.js` or `web.js` adds the first three (a timer runs only while the call waits, `sleep(ms)`, a program's `wait` or a reply's
`read`, and once when it returns), and the gzip decoder is plain JavaScript. Failures are `FileNotFoundError`, `PermissionError`,
`TimeoutError`, `ConnectionError`, `OSError` with a `code`, and the rest of the names Python raises. Everything these hand out belongs to the
call: use a path, a program or a reply inside the slot that made it. Called where no slot is running they throw "no host call in progress".

### An account's HTTP: `LentClient`

A vendor's client for an account type (`SdkProvider`) is not given `http` the module but the one `LentHttp` the host lends it for that
account: paths below the account's address, the credential applied by the host, and the answer limited. Wrap it in the SDK's `LentClient`
(`canoa_sdk.LentClient`, `LentClient` in JavaScript), whose bodies and replies are bytes:

```python
from canoa_sdk import LentClient, Multipart, Sdk

class Vendor(Sdk):
    def __init__(self, http):
        self.client = LentClient(http)

    def models(self):
        return self.client.get("/models").raise_for_status().json()

    def transcribe(self, request):
        form = Multipart().text("model", "m").file("file", "a.wav", "audio/wav", audio_bytes)
        return {"text": self.client.post_multipart("/audio/transcriptions", form).json()["text"]}
```

`get`, `post_json`, `post_bytes` and `post_multipart` (`postJson`, `postBytes`, `postMultipart` in JavaScript) answer a `LentReply`:
`status`, `body` (bytes), `content_type` (`contentType`), `ok`, `text()`, `json()` and `raise_for_status()`. A status is an answer; a request
that could not be made raises. `close()` ends the lent HTTP when the client is closed.

A body that is worth using before it is whole (sound, a long answer) is read as it arrives: `stream(method, path, ...)` and `stream_json(path, value)`
(`streamJson` in JavaScript) make the same request, with the same address, credential, network and time, and answer a `LentStream` as soon as
the head has come. It has `status`, `content_type` (`contentType`), `headers` and `ok` at once, and iterating it gives the body's bytes a chunk
at a time (`for chunk in answer`; in JavaScript `for (const chunk of answer)` or `for await`). `max_bytes` counts across the chunks and a
body that cannot be finished raises from the loop, after the chunks that came. Leaving a `with` block or a loop, or `close()`, ends the body early.

```python
with self.client.stream_json("/audio/speech", {"input": text}) as answer:
    for chunk in answer:
        play(chunk)
```

## Calling the providers the host has loaded, and an extension's own SDK

A slot may call another provider: the backends of a kind the host loaded, or a service an extension declares under a name. The SDK
asks the reach for the name (`host_reach.services()`: its `kind` and `provider`) and Guatiao's own `guatiao.host` (`guatiao/host` in
JavaScript) finds the provider and binds it as the kind. Nothing here is a second route: a provider that is not loaded, or whose
library cannot run, is the same refusal it would be anywhere.

```python
from canoa_sdk import providers_of, service
from canoa_mail_sdk import MailBackendClient

for provider in providers_of(MailBackendClient):         # every loaded provider of `mail_backend`, those that cannot run included
    if provider.available():
        print(provider.key, provider.client().describe()["title"])
backend = service("mail", MailBackendClient)              # the provider an extension declares as `mail`; UnknownServiceError when none does
```

```js
import { MailBackendClient, host } from '../mail-sdk/src/index.js';

generate(request, spawner, content) {                     // the reach lent to the call is current, as for `host()` everywhere
  const first = host().providersOf(MailBackendClient).find((p) => p.available());
  return first.client().describe();
}
```

A `Client` is a provider called the way its kind says. A slot whose last argument is the lent `host_reach` is given the reach of the slot
running; an answer that is plain data comes back as plain data (a map, a list, a string); an object a slot hands over (a mailbox) is a
client of its own kind. A slot the provider left unfilled runs the kind's default, which a script cannot (Guatiao's Python `Remote`
raises `Unsupported` for a null slot), so the client class written for the kind says it: `Unsupported` for every default that is "the
provider cannot".

What a script finds is every provider the host has loaded, whichever library or source offers it: the libraries the host carries (the mail
backends of the Microsoft library, `ews`, `graph` and `outlook`, for one), those of `[host.extensions]` and the other origins'. The script's own
source answers first, so a key it holds is its own, and a source the host scopes to some kinds sees only the providers all of whose kinds are
named. Below the SDK this is Guatiao's host table: `from guatiao import host` in Python (`host.providers("mail_backend")`, `host.get(key)`,
`host.bind(view, KindClass)`) and `import { providers, get, bind } from 'guatiao/host'` in JavaScript, inside a slot.

Look a provider up from a slot, on every call, never when the module loads. In Python what a call took (the pin on the other provider's
library, each object it handed over) is given back when the slot returns, so a call that is abandoned cannot hold a library loaded; in
JavaScript a pin goes when the handle is collected, as Guatiao's QuickJS source does, and an object is `destroy()`ed.

**An SDK for the kinds an extension defines.** `canoa_sdk` carries the kinds {{ name }} comes with. An extension that defines kinds of its own
(`canoa-mail`: `mail_backend` and its `mailbox`) commits their description (`include/<crate>.kinds.json`, with the models' schemas
beside it), written by a test of the crate, and gets an SDK from it for each language, on top of `canoa_sdk`:

```text
python bindings/python/canoa-sdk/tools/write_extension_sdk.py extensions/canoa-mail [--check]
GUATIAO_NODE=<bindings/node/guatiao> node bindings/js/canoa-sdk/tools/write_extension_sdk.mjs extensions/canoa-mail [--check]
```

The Python package is `extensions/canoa-mail/bindings/python/canoa-mail-sdk` (`canoa_mail_sdk`), the JavaScript one
`extensions/canoa-mail/bindings/js/canoa-mail-sdk`: the kinds, a base class for each (`MailBackend` to implement, `Mailbox` for the
object `open` answers with), a client for each (`MailBackendClient`, `MailboxClient`), the models (`TypedDict`s, TypeScript interfaces)
and what the crate also ships (`WELL_KNOWN_FOLDERS`, `find_folder`, `plain_subject`, the refusals a backend makes). A script provider of
`mail_backend` lists the SDK's folder in the source's `paths` the way it lists `canoa_sdk`'s (a JavaScript source also names the
kinds' description in `kinds`, since only the host's own kinds are known to it: `kinds = [".../include/canoa-mail.kinds.json"]`); `examples/providers/python/mail_backend`
and `examples/providers/js/mail_backend` are such a backend, `examples/providers/*/mail_consumer` a script that calls the backends
the host loaded, and `crates/canoa-host/tests/script_providers.rs` runs both through the host.

## A provider in JavaScript

```js
// region_ui.js
import { EnvProfileItem } from './sdk/profile.js';

export class Region extends EnvProfileItem {
  static item = 'region';                       // the id a profile keeps the values under
  static title = 'Region';
  static values = {                             // what the item asks for: a JSON Schema of an object
    type: 'object', required: ['name'],
    properties: { name: { type: 'string', title: 'Name' } },
  };
  static variables = { name: ['REGION'] };      // each text member sets the variables it lists
}
```

```toml
# region_ui.guatiao: what the source reads before it runs anything
type = "js"
name = "region_ui"
version = "1.0.0"
main = "region_ui.js"
kinds = ["profile_item"]
paths = ["."]
```

The module is the library and every class it exports that extends a base class is a provider. A library imports the SDK by a relative
path, since QuickJS resolves nothing else, so a package carries the SDK modules it imports beside it (`sdk/profile.js`, `sdk/kinds.js`,
`sdk/model.js`; the speech classes also `sdk/wait.js`, which lets the host's other calls through while a program runs). The same provider in Python:

```python
# region_ui.py
from dataclasses import dataclass
from typing import Annotated

from canoa_sdk import EnvProfileItem, ui

__version__ = "1.0.0"
__all__ = ["Region"]

@dataclass
class RegionValues:
    name: Annotated[str, ui(placeholder="eu-west")]

class Region(EnvProfileItem):
    item = "region"
    title = "Region"
    values = RegionValues                       # its schema and form come from the dataclass
    variables = {"name": ["REGION"]}
```

## A provider in TypeScript

Write the same provider in a `.ts` or `.mts` file and name it in the manifest (`main = "region_ui.ts"`). {{ name }} strips the types when
it loads the library and runs what is left in QuickJS; the SDK's `.d.ts` files give your editor and `tsc` the types of every base class.

```ts
// region_ui.ts
import { EnvProfileItem } from './sdk/profile.js';

export class Region extends EnvProfileItem {
  static item = 'region';
  static title = 'Region';
  static variables: Record<string, string[]> = { name: ['REGION'] };
}
```

**Types are checked by your own tools, never at load.** The host does not read a `tsconfig.json` and reports no type error: a
provider whose types are wrong loads and runs, so run `tsc --noEmit` (or let your editor) over the library before you publish it.

**Only erasable syntax**, the same TypeScript Node's type stripping runs: removing the types must leave valid JavaScript with the
same behaviour. A file that uses `enum`, a `namespace` that holds values, a parameter property (`constructor(private x: number)`), a
decorator, `import x = require()` or `export =` is refused with its file, line and column in the reason, and the library is not
offered. A `namespace` of types alone, `declare` statements, `import type`, generics, `satisfies` and `as` are fine. Import a file as
`./util.ts`, `./util.mts` or `./util.js` for a file that is itself JavaScript, as the file is named; the `.ts` and `.mts` files of the
library's `paths` are all stripped.

A library with TypeScript is read from a copy under `<home>/typescript`, named by the library and a digest of its files and made
once: a library whose files did not change is not stripped again. A message that names a position in that copy names the TypeScript's
instead. Stripping a source of two thousand lines takes about a millisecond. The source that Guatiao builds into a program of its
own, and a library loaded through it (not `source = "bundled:js"`), is not stripped: give it JavaScript.

## An account provider

An account provider owns the accounts of its kinds: what each holds, how a person signs in to make one, and how it is renewed, what its
plan has left and which models it may use. `AccountProvider` (the SDK's class, `canoa_account_provider` in the table) is coqui-acp's
account provider with the host's reach lent to each slot that works, so what a provider asks of a service (`fetch` and `http` in
JavaScript, `http` in Python, `host()` and `env()` for programs and files) goes where the person's configuration sends it: by the route
the account names (`[host.accounts.NAME] route`), and by the host's own when it names none.

```js
import { AccountProvider, accountKind, credentialSchema, loginMethod, loginOutcome, modelsListed, release } from './sdk/account.js';
import { http } from './sdk/http.js';

export class Accounts extends AccountProvider {
  static title = 'My gateway';
  static offeredKinds = [accountKind({ id: 'my-gateway', title: 'My gateway', provides: ['openai-api'],
    settings: { type: 'object', properties: { base_url: { type: 'string' }, api_key: credentialSchema() } } })];
  static logins = [loginMethod({ id: 'my-key', title: 'Ask the address', produces: 'my-gateway' })];

  login(request, spawner, prompter) {          // the reach is not a parameter: http, fetch and host() find it
    release(spawner, prompter);
    const address = request.toJS().inputs.base_url;
    const key = http.get(`${address}/key`).text().trim();
    return loginOutcome({ kind: 'my-gateway', settings: { base_url: address }, credentials: { api_key: key } });
  }

  models(query, spawner, keeper) {             // asked for an account: its route
    release(spawner, keeper);
    const address = query.toJS().account.settings.base_url;
    return modelsListed(http.get(`${address}/models`).json().data.map((model) => ({ id: model.id })));
  }
}
```

`examples/providers/js/account` is a working one and `examples/providers/python/gateway` its Python twin. What each slot is lent:

| Slot | Reach |
| --- | --- |
| `describe`, `offers`, `provides` | none: they are cheap, the same on every call, and start nothing |
| `login` | the host's own: the account does not exist yet, so it has no route to name |
| `renew`, `usage`, `models` | the account's: the route it names, else the host's |
| `session_copy` (`sessionCopy` in JavaScript) | the account's, though it starts nothing: it answers credentials that work until the login's access token ends and cannot renew it, or refuses as unsupported for a kind with no such copy, as a provider without the slot does. `takes_renewed` of the kind (`reads_file`, `request`, `next_start`) says how a running program takes a renewed one |
| `signed_in` | the host's own: its query names no account |
| `watch` | the account's, for the call that starts the watch only: the watch outlives the call, so what you got from the reach ends when `watch` returns, and the watch reads files through the spawner it was handed |

A slot that is handed `spawner`, `prompter` or `keeper` owns it and destroys it (`release(...)` in JavaScript, `release(...)` in Python).
A route that fails to open refuses the request with the route's error. The host uses coqui-acp's account providers for Claude,
Codex and Pi as well as Anthropic and OpenAI API keys. Their HTTP clients use the active account route through the host's
reader factory.

## Asking for a route: an egress

`http` and `fetch` leave by the route of the call's scope. A provider that must send a request by one route in particular asks the
host for it, as an egress, and the host decides what it may have:

```js
const own = host().egress();              // the route the call's scope uses (an account's route, else the host's)
const corp = host().egress('corp');       // another route of [network.routes], if the person shared it with this scope
const reply = corp.http.get('https://intranet.example/list.json');   // corp.fetch(...) is the standard's, and both leave by `corp` alone
corp.close();                             // optional: it ends with the call
```

```python
from canoa_sdk import egress
with egress("corp") as corp, corp.client() as client:   # pathapi's client; corp.syshttp_client() is syshttp's
    reply = client.request("GET", "https://intranet.example/list.json")
```

No id, or the id of the route the scope itself uses, is always given. Any other route is given only when its table says so:
`[network.routes.corp] share_with = ["account:work"]` (see [Desktop and configuration](configuration.md#the-network)), and a route the scope may not have
raises `UnknownEgressError`, the same error as for a route the host does not have, so a provider cannot tell the two apart or reach
another account's route by naming it. A route that does not open raises a connection error and nothing is sent: no request falls back
to a direct one. An egress is the call's, as the reach is: it ends when the slot returns. `host().provider(kind, id)` binds a loaded
provider by its id; an egress is not found that way, since the host gives those out for the call's scope only.
`examples/providers/js/egress_probe` asks for two.

## Asking for a secret

A provider that needs a key or a password the person keeps in the host's store asks the host for it by its id (the one a `{secret:ID}`
or a `password_secret` names), and the host decides what it may have:

```js
const key = host().secret('work-key');    // a string: use it, then let it go
```

```python
from canoa_sdk import read_secret
key = read_secret("work-key")             # a str; host().secret("work-key") is the same call
```

An account's provider may read the secrets its own account's settings name (`{secret:work-key}` anywhere in a text, or the text under a
member whose name ends in `_secret`). Any other secret is given only to the scopes `[host.secrets.ID] share_with` names (`host`,
`account:NAME`, `session:ID`, `account:*`, `session:*` or `*`; none by default; the host's own scope and a session own none). A secret
the scope may not read raises `UnknownSecretError`, the same error as for one the store holds nothing under, so a provider cannot tell the
two apart or read another account's secret by naming it. A store that is locked raises `SecretUnavailableError` with `locked` true: the
host opens it with what it already holds and never puts a question to the person from inside a call. The value is the call's: keep it
no longer than the request that needs it, and never write it to a log, to a reply the person did not ask for or to a file; the host
never does. `examples/providers/js/secret_probe` asks for five and reports each answer without the value.

## Trying one

Name the folder in the host's `{{ config_file }}`. JavaScript uses the engine the host carries:

```toml
[host.extensions.region]
source = "bundled:js"
provider = "region_ui_region"            # the id of a store_extension provider the library offers, or any id when it offers none
[host.extensions.region.source_settings]
dirs = ["C:/canoa/region"]                # the folders that hold a *.guatiao manifest
```

Every kind the library serves is then offered as an extension's would be: the item in Settings, Profiles, the section in Settings, the
tab in the panel's new-tab menu, the source in a Store type's settings. The host reads `{{ config_file }}`'s `[host]` when it starts.

## Publishing one

A package is a folder: the manifest, `package.json`, the modules and the SDK files they import. Put it in a git repository and list it
in an extensions catalog (see [Desktop and configuration](configuration.md#extensions-catalogs)):

```toml
[extensions.region]
source = "./packages/region"                  # a folder of the catalog's repository, or any git repository
pin = "sha256:<the folder's tree digest>"
runtime = "js"                                # a package of scripts: the folder is the library, no `load`, no platform
provider = "region_ui_region"
needs = { kind = "store_extension", version = "1" }
```

The `pin` is the tree digest of the folder, the one an overlay's pin is. A host that is shown a folder whose digest is not the entry's
refuses it and says which digest it found, so the first install of a new package tells the publisher what to write.

Store, Extensions lists the package. Installing it shows a plan (the source, the digest, the provider, where the files go), fetches the
folder, checks it against the `pin` before keeping a byte, keeps it in `<home>/extensions/NAME` and writes
`source = "bundled:js"`, `source_settings`, `pin` and `root` into `[host.extensions.NAME]`. The digest is checked again each time the host
loads it, so a script that changed since is not run. A package written in Python lists `runtime = "python"` and is refused by a host that
has no Python source: such a host names the package's folder in `{{ config_file }}` under the source it has set up.

**Giving the same package to another host.** A catalog entry is pinned content, so every host that reads the catalog installs the very
same bytes, and each checks them itself. The Store of a paired host is a client of that host's control channel: choose the entry there
(`extension/plan`, then `extension/apply`) and that host fetches the package and keeps it, with no copy made through the host you are
sitting at.

## Packages carried by an overlay

Put a script provider and its imports in `canoa/extensions/NAME/` inside the overlay, with its `.guatiao` manifests at the
package root. A package has one runtime, `type = "js"` or `type = "python"`. Its manifest `paths` stay inside the package.
The Store reads the manifests' `kinds` and shows them with the runtime and digest before you allow the package.

The host reads the installed overlay as it does for hooks. It offers the package only when `[host] allow_extensions` names the
overlay and the digest of that **package folder**, using the overlay tree digest over paths relative to the package. One
digest per overlay selects a package. Editing or updating a file in that package requires allowing its new digest. An
extension whose digest changed is left out and the host logs both digests at info level. Removing the allowance takes it out
when the host reads the configuration again. Restart the host to apply the change to services loaded at startup.

JavaScript uses the built-in source. For Python, configure your Guatiao Python source under `[host.overlay_python]` with
`source`, optional `import_search` and `source_settings`, as with a configured script provider. The host supplies the approved
package's manifests.

A panel provider can call a command exposed by the overlay's `[scripts]` through the launcher under
`overlays/.environments/OVERLAY/commands`. Its host reach still supplies the file and other operations of the provider's kind.

## What ships as scripts

{{ name }}'s own Bitwarden secret provider, the identity and proxy profile items (the proxy itself is the host's, the item only says which
network its values ask for) are packages of JavaScript written with these classes, carried in the
host and offered as an extension's would be. What needs the operating system or the host's own machinery stays Rust: the system
credential store, the proxy and its TLS handling, the agents' adapters and the Store's installers.
