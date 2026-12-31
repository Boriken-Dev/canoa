# canoa-sdk (JavaScript) — API header

ES-module base classes for the providers Canoa loads, `private` and not published. Node 22 or later, or Guatiao's QuickJS source.
Imports only `guatiao`, `guatiao/kinds`, `guatiao/provide` and its own files by relative path. Every class extends
`CanoaProvider` (`slots.js`: `guatiao/provide`'s `Provider` that keeps the call's `host_reach`, below), so Guatiao's statics (`named`, `id`, `displayName`, `meta`, `config`, `configSchema`, `default`,
`available()`) work as documented there; a module exports its provider classes and a `*.guatiao` manifest (`type = "js"`, `name`,
`kinds`, `paths`, `main`) names it.

## Writing a provider in TypeScript

A provider may be a `.ts` or `.mts` file (`main = "quill_ts.ts"` in the manifest; imports name files as they are, `./util.ts` or a
`.js` file beside it). `canoa-host` strips the types with oxc when `source = "bundled:js"` reads the library, then QuickJS runs the
JavaScript. This package's `.d.ts` files (`npm run types`) and `tsc` type the base classes for the author: **types are checked by the
author's tools (tsc, an editor), never at load**, and a type error does not stop a provider from loading.

Only erasable syntax is accepted, as in Node's type stripping. Refused, with the file, line and column in the reason and the library
not offered: `enum` (also `const enum`), a `namespace` that holds values, a parameter property (`constructor(private x)`), a
decorator, `import x = require()` and `export =`. Accepted: interfaces, type aliases, generics, annotations, `as`, `satisfies`, `!`,
`import type`, `declare` statements, abstract classes, a `namespace` of types alone. A `.ts` file is a module whatever its folder's
`package.json` says; for `tsc` give the folder `{ "type": "module" }` (the example does) or use `.mts`. Example:
`examples/providers/js/vendor_ts`, typechecked by `npm test` and loaded by `crates/canoa-host/tests/script_providers.rs`.

## Kinds

```js
class AgentVendor extends Provider {          // vendor.js
  static agent; static title;                 // required; agent = its acp_harness id, else its source's name
  static program; static vendor; static aos; static model_variable; static tool_name; static skills_folder; static home_variable; static home_folder; static mark; static look;   // optional
  static standards = []; static names = []; static markers = []; static context_files = []; static home_context_files = []; static modes = []; static endpoints = [];   // {id, title} lists; endpoints: the https addresses the program reaches
  info()                                      // override to compute the description
}
class StoreExtension extends Provider {       // store.js
  static title; static publisher; static types = [];   // {id, title, stores?, icon?, models?, catalogs?: {noun, plural, lists, format?, defaults?: [{label, provider, fields?, pin?, snapshot?}]}}
}
class ProgramStore extends Provider {         // store.js: info() (the StoreInfo), program, latest, plan, apply
class ModelStore extends Provider {           // store.js: lists, moves and sets up the models of a type's programs; info() (the ModelStoreInfo), list, act, keep, service (each takes the host's spawner)
}
class SpeechProvider extends Provider {       // speech.js: static title, encodings, description, partials, max_seconds, hints, version, built_for; open(request, spawner)
}
class CommandSpeech extends SpeechProvider    // a program the person names: audio on its input (a WAV stream or the samples), text on its output; id `speech_command`; `finish` and the catalog source's read let the host's other calls through while they wait (`yieldCalls` of wait.js, 0 under Node), so a `cancel` during `finish` ends the recording
wavHeader(format); fill(arg, values); languageCode(tag); MAX_OUTPUT; PCM_S16LE
class SpeechOutput extends Provider {         // speech.js: info() (the OutputInfo), voices, say
class AccountSpeech extends Provider {        // speech.js: static services: [{id, title, standard, address, url, credential, summary?, location?, models?: [{id, label}]}], the speech-to-text services the accounts of some kinds can call
}
class SecretProvider extends Provider {       // secret.js: static title, description, can_store, can_list, needs_person; get(request, spawner); names, put, forget refuse with Unsupported
}
class UsageReader extends Provider {          // usage.js: static reader (the id an entry's `usage` names), bucket_prefix; settle_ms = 10000, retries_ms = [], cache_ms = 15000, private_limit_ms = 40000, private_retries_ms = [], stored = false; open(members) answers a UsageReading
}
class UsageReading {                          // usage.js: not a provider: constructor(members); opened(result); read(root, tree) answers reading([...]) or failed(why, retry); processes(root); destroys members when the host lets it go
}
bucket(id, {label, group, models, model_names, unit, used, limit, remaining, resets_at, status, observed_at, evidence}); reading(buckets); failed(why, retry = Retry.NEVER); Retry.{NEVER, NOT_YET, NO_ANSWER}
class FormSecretProvider extends SecretProvider            // the person's form: needs_person, holds nothing
class SystemStoreSecretProvider extends SecretProvider     // a store of keys and texts you supply (read, write, remove), with an index of names
nameOf(request); keepingOf(request); release(spawner)      // a request's name and value, checked as the kind says; lets the host's spawner go
secretOf(request)                                           // the secret an unlock request carries, or undefined when the provider asks the person itself
// SecretProvider#lock(spawner) answers { state: 'unlocked' } and #unlock(request, spawner) throws Unsupported until a subclass overrides them; state is 'unlocked', 'locked' or 'unavailable'; a wrong secret throws BadValue
class ProfileItem extends Provider {          // profile.js: one thing a profile sets; apply(request) -> an effect
  static item; static title; static help; static harnesses = [];   // item = the id the profile keeps its values under
  static values; static form;                 // the values' guatiao schema and intake form, plain data
}
class SettingProfileItem extends ProfileItem  // one text becomes a session setting: static setting, member?, note
class EnvProfileItem extends ProfileItem      // values become variables: static variables = {member: [NAMES]}, lines?, lineLabel, note
class NetworkProfileItem extends ProfileItem  // values become a route effect, the network item's members: `routes` ({route, hosts}), `bypass`, `client_certificate_hosts` (the routes are the host's)
valuesOf(request); textOf(values, name); wordsOf(values, name); effect({env, args, settings, network, notes})
class ContentSource extends Provider              // content.js: a file or folder by URI; static source (the id), title, help, schemes = [scheme(name, title, grammar, { lists, resolves })], endpoints
                                                  // stat(target), list(request), open(request), resolve(target): each answers an object (statFound, listFound, openedInline, resolved) or refused(kind, why); a slot left alone is UNSUPPORTED
class CatalogGenerator extends Provider           // content.js: static generator (the id canoa.cfg records), title, types, reads = 'required' | 'optional' | 'absent', grammar, endpoints, keys, values, form
                                                  // generate(request, spawner, host, reach?) -> the catalog's text; host reads (stat, list, openText, openJson, openBytes, resolve, child) under the entry's source; release both
fieldsOf(request); releaseSpawner(handle)
class SettingsSection extends Provider {      // section.js: static section, title, help, icon, group, under, keywords, texts, collection, stored = 'config'|'provider', values, form
  read()  // {} for a config section; write(values)
}
class PanelTab extends Provider {             // panel.js: static tab, title, help, icon, shows = 'log'|'terminal'|'page'|'surface', shell, url; tail(request), render(request), act(event)
}
class TerminalPanelTab extends PanelTab; class PagePanelTab extends PanelTab   // a page at `url`, on this computer's loopback
class LogPanelTab extends PanelTab   // lines() -> the log's lines, oldest first
class SurfacePanelTab extends PanelTab   // static place = 'bottom'|'side_panel', refreshSeconds?; surface({tab, folder?, place, state}), action({name, surfaceId, context}) -> A2UI message arrays
class FileViewer extends Provider    // viewer.js: static viewer, title, help, mimeTypes, extensions, priority, shows = 'surface'|'page', opensSections; render(request)
class SurfaceViewer extends FileViewer   // surface(file: ViewedFile) -> the A2UI messages, an array of objects
class PageViewer extends FileViewer      // page(file: ViewedFile) -> one self-contained HTML document
class KbProvider extends Provider      // knowledge.js: static provider, title, help, overlays (empty: global); find(query, limit, overlays) -> [{title, text, reference, score}]; document(reference) -> {title, text} (override it and `reads` is true; else Unsupported)
hitsOf(found, note?)                   // what `search` answers
class ViewedFile                         // name, size, data (Uint8Array the host read), mime, truncated, section; text(); never a path
class TelemetryExporter extends Provider {    // telemetry.js: somewhere the host's traces, metrics and events go; static title, help, signals = ['spans','metrics','logs']; export(batch) (throw Gone to be tried again, BadValue to have the batch dropped); flush() does nothing unless overridden
}
class AccountProvider extends Provider {      // account.js: the `canoa_account_provider` kind. Each work slot is lent reach. static title, description, offeredKinds, logins, usageKinds, local; offer(), provides(account) (the `provides` of the kind it names; override when settings pick the standards), login/renew/sessionCopy/watch throw Unsupported (sessionCopy answers `renewed(...)` with a login that cannot renew the kept one, for a session), usage/models answer unsupported/unknown (and release handles); signedIn(query) says whether the program's own login exists (`loginPresent`, `loginAbsent`, `loginUnknown`): Unsupported without `local`, unknown with it, until overridden
}
class AccountWatch   // account.js: stop()
credentialSchema(title?, description?); accountKind(fields); loginMethod(fields); endpointSlot(fields); loginOutcome(fields); modelsListed(models, signedOut?) (a model: id, name, ..., capabilities, capabilities_from, limits); modelsUnknown(reason, unknownKind?); loginPresent(variable?); loginAbsent(reason); loginUnknown(reason); usageUnsupported(reason, account?); renewed(credentials, expiresAt?); renewUnchanged(reason); release(...handles)
class ExtensionContribution extends Provider {   // contribution.js: what an extension gives the host besides providers (the `extension_contribution` kind): static extension (the key of `[ext.ID]`, 1-32 of a-z 0-9 _), title
  // override any of these, each asked { os, arch, settings } (settings = the person's `[ext.ID]`): env -> EnvOp[], defaults / enforced / shared -> object, services -> ServiceDecl[], daemons -> DaemonDecl[], needs -> Need[]; or contribution(request)
  // contribute() answers it as data; a call may use host(), starts nothing that outlives it
}
class HostDaemon extends Provider {              // contribution.js: a process the host keeps (the `host_daemon` kind); name the class with `static id`, the string a DaemonDecl gives as `provider`; program(request) -> string (Unsupported until overridden)
  // override, each asked { name, os, arch, settings }: args -> string[], env -> EnvOp[], workingDir -> string | undefined, ready -> Ready, restart -> Restart, stopSeconds -> number (0: 5), generate -> secret ids the host makes at random once, publishes -> a contribution (in force only while ready; `{port}` in any text); or build(request) -> the plan
}
EnvOp.set | setDefault | prepend | append(name, value, { scope, places }?); EnvOp.remove(name, where?); EnvOp.fromSecret(name, secret, { action?, scope?, places? }?); EnvOp.fromTemplate(name, template, ...)   // template: `{secret:ID}`, `{port}`; scope: all | agents | harness:ID | reach; places: here | NAME | *
Need.setting(id, title, path, more?) | secret(id, title, secret) | unlock(id, title, store) | signIn(id, title, account) | route(id, title, route)   // more: { detail, blocks: ['daemon:EXT/NAME'], required, schema, form }
ServiceDecl.of(name, kind, provider, title?); DaemonDecl.of(name, provider, { title, needs, required }?); contribution({ env, defaults, enforced, shared, services, daemons, needs }); nested('a.b', value) -> { a: { b: value } }
Ready.immediately() | tcp(port) | line('listening on 127.0.0.1:{port}') | http(port, path)   // each takes timeout_seconds = 0 (10); Restart.standard() | never() | by([ms], max?); the plan's members keep the host's names (`working_dir`, `stop_seconds`, `on_failure`, `backoff_ms`)
class ConfigStore extends Provider {           // config.js: where the host's configuration lives; describe, read, get, change, revision throw Unsupported until implemented
class SdkProvider extends Provider {          // sdk.js: a vendor's client for an account type; describe, open(request, http) -> Sdk
class Sdk                                     // sdk.js: the opened client; models, chat, embed, rerank, transcribe, speak, speakStream throw Unsupported until overridden
class ModelGateway extends Provider {         // gateway.js: static kind, vendor, table?; open(request, spawner) -> GatewayLease
}
class GatewayLease   // gateway.js: address(), bearer(), models() (defaults to modelsUnknown)
```

A catalog source's `read` is handed the host's `spawner`: `spawner.spawn(spec)` starts a program as the person, `spawner.readFile(path, max)`
reads a file anywhere the person's account can (an absolute path). A handle's methods are the slot names in camel case. The provider's id
is its `source` (the host finds a source by the id it is described under); `static item`, `section` and `tab` are the ids the profile,
Settings and the panel keep, and the provider's own id stays Guatiao's (`<library>_<class>`).

`describe()` is answered from the statics (`info()`), an absent field left out. A slot a base leaves in place (`open`, `voices`, `say`,
`program`, ...) refuses with `Unsupported` when called; JavaScript has no class-creation check, so a subclass that forgets one is found
by its first call. `kinds.js` (and `kinds.d.ts`) are the kinds written from `crates/canoa/include/canoa.*.kinds.json` by
`tools/write_kinds.mjs` (`--check` says whether they are current); the host's objects (`kinds.ProcessSpawner`, `kinds.InstallTools`)
are the handles a slot receives.

## Calling the providers the host has loaded (`services.js`)

```js
host().services() -> [{ name, kind, provider, title, extension }]       // the services extensions declare, as the host chose them
host().service(name, kind?) -> Client        // the provider an extension declares as `name`, bound as `kind` (a client class, a kind, or a kind's name; the service's own when none); UnknownServiceError when none does, TypeError when it is another kind
host().providersOf(kind) -> LoadedProvider[] // every loaded provider serving `kind`, unavailable ones included
host().provider(kind, id) -> Client          // the loaded provider `id` bound as `kind`; UnknownProviderError when there is none or it serves another kind (an egress is not found this way)
host().egress(id?) -> Egress                 // `egress.js`: one route to send requests by; no id is the call's scope's own, another only when the person shared it with the scope (`[network.routes.ID] share_with`); UnknownEgressError for one the host will not give, the same as for one it lacks
host().secret(id) -> string                   // `held_secret.js` (also `readSecret(id)`): the value of a secret of the host's store; only the ones the call's own account's settings name (`{secret:ID}`) or the person shared with its scope (`[host.secrets.ID] share_with`); UnknownSecretError for any other, the same as for one the store lacks; SecretUnavailableError (`locked` true or false) when the store is locked or did not answer. A string cannot be wiped: hold it no longer than needed, never log it
egress.id, .title, .route                    // the route's name and a sentence of where requests leave by
egress.http.get/post/request/open(...)       // `http.js`'s client, sending by this route alone; egress.fetch(input, init) is the standard's; egress.close() lets go before the call ends
services(), service(name, kind?), providersOf(kind)                      // the same, as functions (`services.js`, also exported by index.js)
class LoadedProvider { key; kinds; displayName; version; serves(kind); whyNot(); available(); client(kind?) -> Client }
class Client { static kind; remote; has(slot); invoke(slot, withReach, ...args); answered(answer) }   // an extension's `consumers.js` subclasses it, one method a slot
//   defaultX(...args): what a slot the provider left unfilled does (X the slot's JavaScript name); Unsupported when not defined
register(...modulesOrClasses)                 // teaches the lookups the kinds of a generated `kinds.js` and the clients of a `consumers.js` by name; canoa-sdk's own are known
useHost(replacement?)                         // a test's stand-in for Guatiao's `guatiao/host`
```

They go through `host_reach.services()`/`service(name)` and Guatiao's `guatiao/host` (`providers`, `get`, `bind`), and use the reach lent to the
slot call in progress like `host()` does: call them from a slot, or inside `bound(reach, ...)`; outside one they throw "no host call in
progress". A client gives the provider it calls that reach where the slot takes one. A pin goes when the handle is collected (QuickJS's
collector); an object a call answered with has `destroy()`.

## An SDK for an extension's kinds

`tools/write_extension_sdk.mjs EXTENSION_FOLDER [--check]` (`GUATIAO_NODE` set) writes `bindings/js/<crate>-sdk/src/{kinds.js,kinds.d.ts,providers.js,consumers.js,models.d.ts}`
from `include/<crate>.kinds.json` (and `.schemas.json`): a base class for each kind (`extends CanoaProvider`, its required slots refusing with
`Unsupported`; an object kind a plain class), a client for each, the models as interfaces. `package.json`, `src/index.js` and `src/canoa.js` (the
one line that names where canoa-sdk is, since the QuickJS source resolves only `guatiao*` and relative paths) are written once and are the extension's own. Canoa-mail's is
`extensions/canoa-mail/bindings/js/canoa-mail-sdk`; `test/extension_sdk.test.mjs` holds the generator's tests.

## Forms (`forms.js`)

`section(id, title, description?)`, `ui(sectionId)` (the `x-section` schema keyword, spread into an `s` builder's keywords),
`when(field, equals)` and `formMeta({ sections, fields })` (the `meta` entry `{ form }`, for `static meta`). The schema is
`static config = s.object({...})` from `guatiao/provide`. There is no field type of Canoa's own. In a list whose entries hold
secrets, mark the field that names an entry (`s.string({ 'x-identity': true })`), and what decides who receives a secret
(`{ 'x-destination': true }`): with no such name, entries are told apart by what a form shows, and where that does not decide,
the secret is asked for again.
- `SdkProvider`, `Sdk` and `LentHttp` in `kinds.js` (generated from `canoa.sdk_provider.kinds.json`): a vendor's client for an account type, as in the Python SDK's header (an `HttpRequest`'s and an `HttpReply`'s `body` are a `Uint8Array`, a multipart form built by the provider). `new LentClient(http)` wraps it: `get(path, options)`, `postJson(path, value, options)`, `postBytes(path, contentType, data, options)`, `postMultipart(path, form, options)` (options `headers`, `maxBytes`, `timeoutSecs`) and `request(method, path, { body })` answer a `LentReply` (`status`, `body` a `Uint8Array`, `contentType`, `ok`, `text()`, `json()`, `raiseForStatus()`); `new Multipart(boundary?).text(name, value).file(name, fileName, contentType, data)` has `contentType` and `finish()`; `stream(method, path, options)` and `streamJson(path, value, options)` answer a `LentStream` once the head has come (`status`, `contentType`, `headers`, `ok` at once; `next()` is a `Uint8Array` or `null` at the end, `read()` the rest, and it iterates as `for (const chunk of answer)` and `for await`; `close()` stops it); `close()` destroys the lent HTTP.

## Files, programs and the network (`host.js`, `path.js`, `process.js`, `http.js`, `web.js`)

What a slot reaches through the host: the `host_reach` it was lent, as hosts with paths and programs and as an HTTP client. **All of it
is synchronous**: both engines refuse a promise as a slot's answer, and QuickJS runs promise reactions only after the outermost call
returns, so there is no `await` inside a slot. Importing the modules needs no extra package and no engine feature beyond ES2023.

```js
host() -> Host                               // this computer: always the place `here`, whatever the session runs on
env(name?) -> Host                           // the environment `name`; none: the scope's place (the session's environment). UnknownPlaceError for one the host does not have
places() -> PlaceInfo[]                      // `here` first, then [host.environments] in order: name, title, os, arch, paths ('posix' | 'windows'), local, state, detail, exec, files, terminal, home, cwd
scope() -> { kind, name, place, route, accountHttpVersion? } // accountHttpVersion === 1 for origin-scoped account HTTP
current() -> Reach | undefined               // the lent handle itself; undefined outside a slot call
bound(reach, () => ...)                      // makes `reach` current while the function runs (a test's way to call code that uses host())
forgetHosts()                                // drops the Hosts made so far, so the next host() or env() describes its place again
class Host { name; place; info() -> { osFamily, osName, architecture }; path(...segments) -> Path;
             run(command, options?) -> CompletedProcess; spawn(command?, options?) -> Process;
             services(); service(name, kind?); providersOf(kind) }   // the last three are the host's, whichever place this names (above)
```

`command` is an array (the program and its arguments, never through a shell) or a string (a script the place's shell runs: `sh`, or `cmd`
where its paths are Windows'; `options.shell` names another). `run` options: `cwd`, `env` (`{ NAME: value }`, `null` removes a variable),
`input` (string or bytes), `timeout` (seconds: the program is killed and `TimeoutExpired` raised), `check` (default `true`: a status other
than 0 is `CalledProcessError { returncode, cmd, stdout, stderr }`), `captureOutput` (default `true`), `text` or `encoding` (output as a
string; bytes otherwise). It answers `CompletedProcess { args, returncode, stdout, stderr }`. `spawn` takes `cwd`, `env`, `encoding`,
`shell`, `executable` (what starts when there is no command) and `terminal` (`true` or `{ columns, rows }`: a terminal, which needs a
program, an array, and `NotImplementedError` otherwise) and answers a `Process`: `read(size?)`, `readStderr(size?)` (some bytes or text
once there are any, nothing at the end; all of it with no size), `write(data)`, `sendEof()`, `wait(timeout?)` (the status, or
`TimeoutExpired`), `terminate()`, `kill()`, `resize(columns, rows)`, `close()`, `returncode` (null while it runs), and `Symbol.dispose`.
A text `read(size)` never cuts a character.

```js
class Path {                                 // pathapi's shape in camel case, in the syntax of its place (posix or windows)
  place; paths; name; stem; suffix; suffixes; parent; parents; parts; drive; root; anchor;
  isAbsolute(); joinpath(...s); withName(n); withStem(s); withSuffix(s); relativeTo(o); isRelativeTo(o); equals(o); toString(); toJSON();
  absolute(); resolve();                     // a relative path is taken from the place's cwd (else its home, else its root); resolve() takes out `.` and `..` by name
  stat({ followSymlinks }) -> FileStat; lstat(); exists(); isFile(); isDir(); isSymlink();
  iterdir() -> Path[]; glob(pattern) -> Path[]; walk() -> [Path, string[], string[]][];
  readBytes(); readText(encoding?); writeBytes(data); writeText(text);        // a write is all or nothing; the folder above must exist
  open(mode = 'r') -> FileHandle;            // r w a x + b, as Python's open; read(size?), write(data), seek(offset, whence), tell(), truncate(size?), close()
  mkdir({ parents, existOk, mode }); unlink({ missingOk }); rmdir(); rm({ recursive, missingOk });
  rename(target); replace(target); readlink(); symlinkTo(target, isDir); chmod(mode); utime({ atime, mtime }); touch({ existOk }); copy(target);
}
class FileStat { kind; size; mode; mtimeMs; atimeMs; ctimeMs; mtime; atime; ctime; nlink; uid; isDir(); isFile(); isSymlink() }
```

Names are pure (they need no call); everything else looks the reach up when it runs, so a `Host`, `Path` or `Process` made in one slot call
raises "no host call in progress" when used outside one, and a file, process or reply opened in a call is let go with it (a program still
running is killed with its tree). A file opened with `open` is closed with `close()`. `rename` across places is `OSError` `EXDEV`;
`copy` crosses them.

```js
http.request(method, url, init?) -> HttpReply | StreamedReply      // `init.stream: true` answers the second
http.get(url, init?); http.post(url, body, init?)
http.open(method, url, init?) -> Exchange                          // write(data), finish() -> StreamedReply, cancel(): a request body written as it goes; no redirect is followed
fetch(input, init?) -> Promise<Response>                           // the standard's shape over http.request; the promise is already settled
```

`init`: `headers` (object, pairs or `Headers`), `body` (string, bytes, `URLSearchParams`, or an iterable of byte chunks sent through a streamed
request, chunked unless `bodyLength` says how long), `json`, `timeout` (seconds, or `[connect, read]`), `deadline` (seconds for all of it),
`redirects` (default 20; `0` returns the redirect), `decode` (default `true`), `auth` (`{ username, password }`, Basic), `signal`,
`maxReplyBytes` (default 8 MiB), `stream`. A reply is `{ status, statusText, headers, url, redirected, ok }` and, whole, `body` (bytes),
`bytes()`, `text()`, `json()`; streamed, `read(size?)` (some bytes, none at the end), the same three, iteration over chunks, `close()`.
The request leaves by the route the call's scope selected, with the person's proxy and client certificates, and never directly when
that route does not open. The host is asked for one request with `max_redirects = 0` and `decode = false`; **this client** follows the
redirects of `GET`, `HEAD` and `OPTIONS` (any other method's redirect is the reply; `Authorization`, `Cookie` and `Proxy-Authorization` are
dropped when the scheme, host or port changes), decodes `gzip` and `deflate` bodies (`inflate.js`, plain JavaScript; `br` and `zstd`
are left as received) and sends `Accept-Encoding: gzip, deflate` unless the headers name one. A URL with credentials in it is refused
(`ValueError`: use `auth`); an error status is a reply; a reply past `maxReplyBytes` is `OSError` `EFBIG` (stream it instead).
`Headers`, `Request`, `Response`, `AbortController` and `AbortSignal` are the standard's (`web.js`); a `Response`'s body methods answer
settled promises.

A failure of the reach starts with a word and is thrown as the error JavaScript callers know for it (`errors.js`, all with `code` and
`errno` as a Node error): `not_found` `FileNotFoundError` (ENOENT), `denied` and `outside_root` `PermissionError`, `exists`
`FileExistsError`, `not_a_directory` `NotADirectoryError`, `is_a_directory` `IsADirectoryError`, `not_empty`, `invalid`, `io`,
`crosses_devices`, `too_large` `OSError` (ENOTEMPTY, EINVAL, EIO, EXDEV, EFBIG), `timeout` `TimeoutError`, `connect`, `proxy`, `route`
`ConnectionError`, `tls` `TlsError`, `unsupported` `NotImplementedError`. No address, header or body is in a message. A status with no word is
the error of its kind (`NotFound` `FileNotFoundError`, `Gone` `ConnectionError`, `BadValue` `ValueError`, `Busy` `BlockingIOError`).

**How a slot gets the reach.** The host passes it as the slot's last argument. Every SDK base class extends `CanoaProvider` (`slots.js`),
whose constructor wraps the methods of the provider's class so that the trailing argument, when it is a `host_reach`, is kept as the
current one for the call (a stack, since `yieldCalls()` runs other calls inside a waiting one) and taken out of the arguments unless the
method names a parameter for every argument, the reach too (`generate(request, spawner, content, reach)`; the base classes' declarations
name it for `CatalogGenerator.generate`). A method with a rest parameter does not count as naming it. `host()`, `env()`, `http` and `fetch`
find it by itself.

**What the engine lacks.** `web.js` puts on `globalThis` what is missing (nothing under Node, which has them): `URL` and `URLSearchParams`
(`url.js`: the standard's parsing for `http(s)`, `ws(s)`, `ftp`, `file` and opaque schemes; no internationalised host names), `Headers`, `Request`,
`Response`, `fetch`, `AbortController`, `AbortSignal`, `setTimeout`, `setInterval` and their clears. Import `index.js` or `web.js` for
that; `http.js` uses the engine's `URL` when there is one and its own when not. There is no event loop between calls, so a timer runs
only while the call waits (`sleep(ms)`, a program's `wait`, a reply's `read`, each of which calls `tick()`: due timers run and
`yieldCalls()` lets other calls through) and once more when the call returns, and a timer not due then is dropped. Under Node `sleep` blocks
the thread; under QuickJS nothing blocks, so `sleep` looks at the clock and counts against the call's operations: wait for a program
or a reply (they block in the host) when the wait is long.

Tests: `test/support/fake_reach.mjs` is a stand-in `host_reach` over temporary folders, real child processes and real HTTP (the SDK is
synchronous, so a worker thread does the asynchronous work while the test's thread waits on `Atomics.wait`); `bound(fake, () => ...)`
makes it current. `examples/providers/js/reach` (a catalog generator and a log tab), `reach_probe` (the steps `script_providers.rs` runs
against the real host under QuickJS) and `reach_ts` (TypeScript) use it.
