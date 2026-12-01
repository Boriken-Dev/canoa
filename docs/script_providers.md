# Providers written as scripts

Most of what {{ name }} offers a person is a **provider** of a kind: a secret provider, a profile item, a catalog source, a page of Settings,
a tab of the panel, a Store type, a speech engine, an agent's description. A provider does not have to be Rust. It can be a few lines of
JavaScript or Python that subclass a base class of the {{ name }} SDK, and the same files run on Windows, Linux and macOS with nothing to build.
A script is shared between hosts as the files it is.

| Kind | What it is | JavaScript and Python base classes |
| --- | --- | --- |
| `agent_vendor` | who an agent is and how {{ name }} shows it | `AgentVendor` |
| `usage_reader` | how an agent's quota is read | `UsageReader`, `UsageReading` |
| `store_extension`, `program_store`, `model_store` | a Store type, a program the Store installs, and the models it lists | `StoreExtension`, `ProgramStore`, `ModelStore` |
| `secret_provider` | somewhere a secret comes from; a provider that holds its secrets behind a password also answers `lock` and `unlock` (both optional) | `SecretProvider`, `FormSecretProvider`, `SystemStoreSecretProvider` |
| `profile_item` | one thing a profile may set | `ProfileItem`, `SettingProfileItem`, `EnvProfileItem`, `NetworkProfileItem` |
| `catalog_source` | where a Store type's catalog comes from | `CatalogSource`, `CommandCatalogSource`, `ReadCatalogSource` |
| `content_source` | a file or a folder by URI, for the schemes it serves (read-only) | `ContentSource` |
| `catalog_generator` | what makes a catalog from what a source holds | `CatalogGenerator` |
| `settings_section` | a page, or a group on a page, of Settings | `SettingsSection` |
| `notifier` | somewhere a notice about what happened on the host is sent | `Notifier` |
| `panel_tab` | a kind of tab of the bottom panel | `PanelTab`, `TerminalPanelTab`, `LogPanelTab` |
| `file_viewer` | a way to show a file of some type in the Files surface | `FileViewer`, `SurfaceViewer`, `PageViewer` |
| `telemetry_exporter` | somewhere the host's traces, metrics and events go | `TelemetryExporter` |
| `speech_provider`, `speech_output` | dictation and a voice | `SpeechProvider`, `SpeechOutput` |
| `account_speech` | the speech-to-text services the accounts of some kinds can call | `AccountSpeech` |

The classes after the first of each row mirror what {{ name }} carries: subclass one to change a few words, or read it as the example.
The SDK is in `bindings/js/canoa-sdk` (plain ES modules with `.d.ts` files, so TypeScript works too) and `bindings/python/canoa-sdk`; each
has an `AGENTS.md` with the whole API, and `examples/providers` has a library of each language that serves four kinds.

## What runs it

**JavaScript is built in.** {{ name }} carries QuickJS, so a script in JavaScript needs no installed runtime, on any platform it runs on.
**Python is optional**: a Guatiao source for Python (`guatiao_source_py`) loads a library written in Python for a person who has Python,
which the Store's Programs list installs. Nothing {{ name }} ships depends on it.

A script has no files, network or programs of its own. It is handed what it may use:

- a **spawner**, for a secret provider, a catalog source, a program store and a speech engine: it starts a program as the person
  (`spawn`) and, for a catalog source, reads a file anywhere the person's account can (`readFile` in JavaScript, `read_file` in Python,
  by an absolute path). Every program a script runs starts through it, and the script destroys it when the call ends.
- **tools**, for a program store: a checked download and a safe unpack.
- a **reach**, the last argument of every slot a provider answers after `describe`: the host's own view of what it lets a library reach
  (programs, terminals and files of this computer or of an environment, and HTTP through the route the call's scope selected), lent for
  the call only. The Python SDK keeps it for the call, so a slot need not name it (`read(self, request, spawner, fetch)`; one that does
  name it, `read(self, request, spawner, fetch, reach)`, is handed it too), and `host()`, `env()` and `canoa_sdk.http` use it. A function
  in JavaScript may ignore it, since it takes no more arguments than it names; the JavaScript SDK does not read from it yet.

### Files, programs and the network from Python

Inside a slot, `canoa_sdk.host()` is this computer and `canoa_sdk.env(name)` an environment ({{ name }}'s `[host.environments]`; with no
name, the one the session runs in), each a [`hostctl`](https://github.com/jose-pr/hostctl) host: `path()` is a
[`pathapi`](https://github.com/jose-pr/pathlib-next) path (`read_text`, `write_bytes`, `iterdir`, `open`, `mkdir`, `unlink`, `rename`, ...),
`run()` is `subprocess.run`'s shape (a list is a program and its arguments, `input`, `cwd`, `env`, `timeout`, `check`), `spawn()` starts a
program you read from and write to (on a terminal with `terminal=True` where the place has one), and `info()` says what the place is.

```python
from canoa_sdk import CatalogSource, env, fields_of, http

class Listing(CatalogSource):
    source = "listing"
    title = "A listing"
    types = ["skills"]

    def read(self, request, spawner, fetch):
        spawner.destroy(); fetch.destroy()
        file = env().path(fields_of(request)["path"])          # the session's environment
        if file.is_file():
            return file.read_text(encoding="utf-8")
        with http.client() as client:                          # through the host's network
            return client.request("GET", fields_of(request)["mirror"]).read().decode()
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
`sdk/model.js`; the speech and catalog source classes also `sdk/wait.js`, which lets the host's other calls through while a program runs). The same provider in Python:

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

## What ships as scripts

{{ name }}'s own Bitwarden secret provider, the identity and proxy profile items (the proxy itself is the host's, the item only says which
network its values ask for) and the command and read catalog sources are packages of JavaScript written with these classes, carried in the
host and offered as an extension's would be. What needs the operating system or the host's own machinery stays Rust: the system
credential store, the proxy and its TLS handling, the agents' adapters and the Store's installers.
