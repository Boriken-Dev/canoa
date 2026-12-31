# canoa-sdk — API header

Python base classes for the providers Canoa loads. Python 3.9 or later; depends on Guatiao's Python binding (`guatiao`), which a
guatiao source puts on `sys.path`; the extras `host` (`hostctl>=0.4.1,<0.5`, `pathapi>=0.1.2,<0.2`) and `http` (`syshttp>=0.1.1,<0.2`) are
what `host()`, `env()` and `canoa_sdk.http` use, imported when a call needs them. Not published. Names are `canoa_sdk.<module>.<name>`, all re-exported from `canoa_sdk` except
`canoa_sdk.acp` and `canoa_sdk.kinds`.

## A provider

A provider is a class in a module that lists it in `__all__`; the module is the library (its `__version__` is the version), and a
`*.guatiao` manifest (`type = "python"`, `module`, `kinds`, `paths`) names both. The provider's id is `<module>_<class in snake case>`;
Guatiao's class keywords (`named`, `id`, `display_name`, `meta`, ...) work as they do on `guatiao.provide.Provider`.

Every base class takes two more keywords: `form=<dataclass>` (the form of the provider's settings, below) and `abstract=True` (a base
for other classes: it may leave `@abstract` slots in place; a class that does not say it leaves one is a `TypeError` naming it).

## Kinds

```python
class AgentVendor:        # canoa_sdk.vendor: who an agent is and how Canoa shows it
    agent: str; title: str                                   # required; agent = its acp_harness id, else its source's name
    program = vendor = aos = model_variable = tool_name = skills_folder = home_variable = home_folder = mark = look = None
    standards: Sequence[StandardTitle] = (); names = markers = context_files = home_context_files = endpoints = (); modes: Sequence[ModeTitle] = ()   # context_files: project context files it loads itself, as `AGENTS.md`
    def info(self) -> VendorInfo                             # override to compute the description
class StoreExtension:     # canoa_sdk.store: adds types to the Store
    title: str; publisher: str; types: Sequence[ExtensionType] = ()   # ExtensionType: id, title, stores, icon, models, catalogs (CatalogWords: noun, plural, lists, format, defaults of DefaultCatalog)
    def info(self) -> ExtensionInfo
class ProgramStore:       # canoa_sdk.store: knows one program; abstract slots program, latest, plan, apply
class ModelStore:         # canoa_sdk.store: lists, moves and sets up the models of a type's programs; info() (the ModelStoreInfo), abstract slots list, act, keep, service (each takes the host's spawner)
    def info(self) -> dict                                   # the StoreInfo
class SpeechProvider:     # canoa_sdk.speech: audio in, text out; abstract slot open(request, spawner) -> SpeechSession
    title: str; encodings: Sequence[str]; description = max_seconds = version = built_for = None; partials = False; hints = ()
class SpeechOutput:       # canoa_sdk.speech: text in, audio out; abstract slots voices, say; info() -> dict (the OutputInfo)
class AccountSpeech:      # canoa_sdk.speech: the speech-to-text services the accounts of some kinds can call; services: Sequence[AccountSpeechService] (id, title, standard, address, url, credential, summary, location, models: [AccountSpeechModel(id, label)])
class SecretProvider:     # canoa_sdk.secret: somewhere a secret comes from; abstract slot get(request, spawner); names, put, forget refuse UNSUPPORTED
    title: str; description = None; can_store = can_list = needs_person = False
class UsageReader:        # canoa_sdk.usage: how an agent's own quota is read; reader: str, bucket_prefix: str, settle_ms = 10000, retries_ms = (), cache_ms = 15000, private_limit_ms = 40000, private_retries_ms = (), stored = False; abstract slot open(members) -> UsageReading
class UsageReading:       # canoa_sdk.usage: __init__(members); opened(result); abstract-ish read(root, tree) -> reading([...]) or failed(why, retry); processes(root) -> list[int]
bucket(id, *, label, group, models, model_names, unit, used, limit, remaining, resets_at, status, observed_at, evidence) -> dict; reading(buckets); failed(why, retry=Retry.NEVER); Retry.NEVER|NOT_YET|NO_ANSWER
class FormSecretProvider(SecretProvider)         # the person's form: needs_person, holds nothing
class SystemStoreSecretProvider(SecretProvider)  # a store of keys and texts you supply (abstract read, write, remove), with an index of names
name_of(request) -> str; keeping_of(request) -> (name, value)   # a request's name and value, checked as the kind says
class Lock(state="unlocked", why=None, takes_secret=False, makes_store=False)       # what lock() answers (.to_data()): state is unlocked, locked or unavailable
secret_of(request) -> Optional[str]                              # the secret an unlock() request carries; None when the provider asks the person itself
# SecretProvider.lock(spawner) answers unlocked and .unlock(request, spawner) refuses UNSUPPORTED until a subclass overrides them; a wrong secret raises BadValue
class ProfileItem:        # canoa_sdk.profile: one thing a profile sets; abstract slot apply(request) -> an effect (effect(...))
    item: str; title: str; help = None; harnesses = ()        # item = the id the profile keeps its values under
    values = None         # a dataclass: its schema (Guatiao) and form (canoa_sdk.forms); values_schema / values_form give plain data instead
class SettingProfileItem(ProfileItem)   # one text becomes a session setting: setting, member = None, note
class EnvProfileItem(ProfileItem)       # values become variables: variables = {member: [NAMES]}, lines = None, line_label, note
class NetworkProfileItem(ProfileItem)   # values become a route effect, the network item's members: `routes` ({route, hosts}), `bypass`, `client_certificate_hosts` (the routes are the host's)
values_of(request); text_of(values, name); words_of(values, name); effect(env=, args=, settings=, network=, notes=); RouteEffect
class ContentSource:      # canoa_sdk.content: a file or folder by URI; source: str (the id), title, help = None, schemes = [scheme(name, title, grammar, lists=, resolves=)], endpoints = ()
                          # stat(target), list(request), open(request), resolve(target): each answers a dict (stat_found, list_found, opened_inline, resolved) or refused(kind, why); a slot left alone answers UNSUPPORTED
class CatalogGenerator:   # canoa_sdk.content: generator: str (the id canoa.cfg records), title, types = (), reads = "required" | "optional" | "absent" (the entry's source), grammar = None, endpoints, keys, values = None
                          # abstract slot generate(request, spawner, host) -> the catalog's text; host reads (stat, list, open_text, open_json, open_bytes, resolve, child) only under the entry's source; destroy both objects
request_of(request); fields_json(request); stat_file(size=, etag=, content_type=, revision=, immutable=); stat_dir(); stat_found(stat); list_found(entries, next=); opened_inline(stat, data); resolved(uri, revision, immutable=); refused(kind, why, retry_after_seconds=); scheme(...)
class SettingsSection:    # canoa_sdk.settings: section, title, help, icon, group, under, keywords, texts, collection (a list of rows a service's control methods manage), stored = "config" | "provider", values; read(), write(values)
class PanelTab:           # canoa_sdk.panel: tab, title, help, icon, shows = "log" | "terminal" | "page" | "surface", shell, url; tail(request), render(request), act(event)
class TerminalPanelTab(PanelTab); class PagePanelTab(PanelTab)   # a page at `url`, on this computer's loopback
class LogPanelTab(PanelTab)   # lines() -> the log's lines, oldest first
class SurfacePanelTab(PanelTab)   # place = "bottom" | "side_panel", refresh_seconds; surface(request), action(event) -> lists of A2UI messages
    # request: tab, folder (when set), place, state (data models by surface id); event: name, surfaceId, context
class FileViewer:         # canoa_sdk.viewer: viewer, title, help, mime_types, extensions, priority, shows = "surface" | "page", opens_sections; render(request)
class SurfaceViewer(FileViewer)   # surface(file: ViewedFile) -> the A2UI messages, a list of dicts
class PageViewer(FileViewer)      # page(file: ViewedFile) -> one self-contained HTML document
class ViewedFile          # name, size, data (bytes the host read), mime, truncated, section; text(); never a path
class KbProvider:         # canoa_sdk.knowledge: provider, title, help, overlays (empty: global); find(query, limit, overlays) -> [Hit | dict]; document(reference) -> Document | dict (override it and `reads` is true; else UNSUPPORTED)
class Hit                 # canoa_sdk.knowledge: title, text, reference, score (0 to 1)
class Document            # canoa_sdk.knowledge: title, text
hits_of(found, note?)     # what `search` answers
class TelemetryExporter:  # canoa_sdk.telemetry: somewhere the host's traces, metrics and events go; title, help, signals = ["spans", "metrics", "logs"]; abstract slot export(batch) (raise Gone to be tried again, BadValue to have the batch dropped); flush() does nothing unless overridden; the settings are the `__init__` arguments
class AccountProvider:    # canoa_sdk.account: the `canoa_account_provider` kind. Each work slot is lent reach. title, description, kinds_offered ([AccountKindInfo]), logins ([LoginMethodInfo]), usage_kinds, local; offer(), provides(account) (the `provides` of the kind it names; override when settings pick the standards), login/renew/session_copy/watch refuse UNSUPPORTED (session_copy answers `renewed(...)` with a login that cannot renew the kept one, for a session), usage/models answer unsupported/unknown (and release handles); signed_in(query) says whether the program's own login exists (`login_present`, `login_absent`, `login_unknown`): UNSUPPORTED without `local`, unknown with it, until overridden
class AccountWatch        # canoa_sdk.account: stop()
credential_schema(title?, description?); models_listed(models, signed_out=False) (ModelInfo: id, name, ..., capabilities, capabilities_from, limits=ModelLimits); models_unknown(reason, unknown_kind?); login_present(variable?); login_absent(reason); login_unknown(reason); usage_unsupported(reason, account?); renewed(credentials, expires_at?); renew_unchanged(reason); release(*handles)
class ExtensionContribution:  # canoa_sdk.contribution: what an extension gives the host besides providers (the `extension_contribution` kind): `extension: str` (the key of `[ext.ID]`, 1-32 of a-z 0-9 _), `title: str`
    # override any of these, each asked the ContributeRequest (os, arch, settings = the person's `[ext.ID]`): env -> [EnvOp], defaults / enforced / shared -> dict, services -> [ServiceDecl], daemons -> [DaemonDecl], needs -> [Need]; or contribution(request) -> Contribution
    # contribute() answers it as data; a call may use host(), starts nothing that outlives it
class HostDaemon:         # canoa_sdk.contribution: a process the host keeps (the `host_daemon` kind); name the class with `id="..."`, the string a DaemonDecl gives as `provider`; abstract slot program(request) -> str
    # override, each asked the DaemonRequest (name, os, arch, settings): args -> [str], env -> [EnvOp], working_dir -> str | None, ready -> Ready, restart -> Restart, stop_seconds -> int (0: 5), generate -> [secret ids the host makes at random once], publishes -> Contribution (in force only while ready; `{port}` in any text); or build(request) -> DaemonPlan
EnvOp.set | set_default | prepend | append(name, value, *, scope=(), places=()); EnvOp.remove(name, ...); EnvOp.from_secret(name, secret, *, action=EnvAction.SET, ...); EnvOp.from_template(name, template, ...)   # template: `{secret:ID}`, `{port}`; scope: all | agents | harness:ID | reach; places: here | NAME | *
Need.setting(id, title, path, **more) | secret(id, title, secret) | unlock(id, title, store) | sign_in(id, title, account) | route(id, title, route)   # more: detail, blocks=[`daemon:EXT/NAME`], required, schema, form
ServiceDecl(name, kind, provider, title=None); DaemonDecl(name, provider, title=None, needs=[], required=False); Contribution(env, defaults, enforced, shared, services, daemons, needs); nested("a.b", value) -> {"a": {"b": value}}
Ready.immediately() | tcp(port) | on_line("listening on 127.0.0.1:{port}") | http(port, path)   # each takes timeout_seconds=0 (10); Restart.standard() | never() | by([ms], max=None); DaemonPlan(program, args, env, working_dir, ready, restart, stop_seconds, generate, publishes)
class ConfigStore:        # canoa_sdk.config: where the host's configuration lives; abstract slots describe, read, get, change, revision
class SdkProvider:        # canoa_sdk.sdk: a vendor's client for an account type; abstract slots describe, open(request, http) -> Sdk
class Sdk:                # canoa_sdk.sdk: the opened client; models, chat, embed, rerank refuse UNSUPPORTED until overridden
class ModelGateway:       # canoa_sdk.gateway: kind, vendor, table?; abstract slot open(request, spawner) -> GatewayLease
class GatewayLease        # canoa_sdk.gateway: address() -> str, bearer() -> str, models() -> ModelListing (defaults to unknown)
request_of(request) -> dict
```

A catalog source's `read` is handed the host's `spawner`: `spawner.spawn(spec)` starts a program as the person, `spawner.read_file(path, max)`
reads a file anywhere the person's account can (an absolute path); the source destroys it. A class that names its `source` is the provider
of that id (the host finds a source by the id it is described under); `item`, `section` and `tab` are the ids the profile, Settings and the
panel keep, and the provider's own id stays Guatiao's (`<module>_<class in snake case>`).

Models (`VendorInfo`, `StandardTitle`, `ModeTitle`, `ExtensionInfo`, `ExtensionType`, `SpeechInfo`, `ProviderInfo`, `Held`, `ItemEffect`, `RouteEffect`, `ReaderInfo`) are dataclasses with `to_data()`: the
plain map the host reads, an absent (`None`) field left out. The host checks what a provider answers and says why it refuses it in
its log; the SDK checks only what a missing attribute makes impossible.

`SpeechSession`, `SpeechUtterance` and the kinds' other object classes (`kinds.ProcessSpawner`, `kinds.InstallTools`, ...) are the
protocol classes a slot's objects are, written from `crates/canoa/include/canoa.*.kinds.json` into `canoa_sdk/kinds.py` by
`tools/write_kinds.py` (`--check` says whether it is current). `canoa_sdk.acp` re-exports coqui-acp's `AcpHarness`, `AccountProvider`,
`AccountKeeper`, `AccountWatch`, `AgentProvider`, `AgentSession`, `Channel`, `ChannelSink` and `LoginPrompter`; it needs coqui-acp's `python` folders on `sys.path` and says so when
they are not.

## Forms (`canoa_sdk.forms`)

The settings are a dataclass (what Guatiao reads a schema from). `ui(section=, placeholder=, unit=, visible_when=(field, value))` is
metadata for `Annotated[T, ui(...)]`; `section(id, title, description=None)` names a section (a dataclass may list them in a
`__sections__` tuple); `form_of(dataclass, sections=())` is the guatiao-intake form document, `form_meta(dataclass)` the `meta` entry
(`{"form": ...}`), and a provider class given `form=` carries it. There is no field type of Canoa's own.

In a list whose entries hold secrets, mark the field that names an entry (`Annotated[str, {"x-identity": True}]`), and what
decides who receives a secret (`{"x-destination": True}`). With no such name, entries are told apart by what a form shows, and
where that does not decide, the secret is asked for again.

## Files, programs and the network (`canoa_sdk.reach`, `canoa_sdk.http`)

What a slot reaches through the host: the `host_reach` it was lent, as `hostctl` hosts and `pathapi`/`syshttp` clients. Importing these
imports none of the libraries; a call that needs one raises `ImportError` naming the extra (`pip install "canoa-sdk[host]"`).

```python
host() -> hostctl.Host                      # this computer: always the place `here`, whatever the session runs on
env(name: str | None = None) -> hostctl.Host   # the environment `name`; None: the scope's place (the session's environment). UnknownPlaceError (a LookupError) for one the host does not have
places() -> list[PlaceInfo]                 # `here` first, then [host.environments] in order: name, title, os, arch, paths ("posix" | "windows"), local, state, detail, exec, files, terminal, home, cwd
scope() -> ReachScope                       # kind, name, place, route, account_http_version (1 for origin-scoped account HTTP)
current() -> kinds.HostReach                # the lent handle itself; RuntimeError outside a slot call
bound(reach)                                # context manager that makes `reach` current (a test's way to call code that uses host())
class UnknownPlaceError(LookupError)
```

A host is hostctl's: `path(*segments)` (a `pathapi.Path`), `run(command, *args, input=, cwd=, env=, timeout=, check=True, text=, encoding=, capture_output=True)`
(a `subprocess.CompletedProcess`), `spawn(command, *args, terminal=, encoding=, errors=)` (a `hostctl.process.Process`: `read`, `read_stderr`,
`write`, `send_eof`, `wait`, `terminate`, `kill`, `resize`, `close`, `returncode`), `info()` (a `HostInfo`: `os_family` is the place's `paths`,
`os_name` its `os`, `architecture` its `arch`). One host per place is made at its first use and kept; it holds no reach, so it is good in every
later call, and `forget_hosts()` (`canoa_sdk.reach.system`) drops them. The scheme is hostctl's: `HostConfig("canoa:")` (the scope's place),
`"canoa://here"`, `"canoa://NAME"` (registered through the `hostctl.configs` entry point and when `canoa_sdk.reach.system` is imported); a URI carries no
credential and no query.

```python
canoa_sdk.reach.system:  CanoaConfig, CanoaHost, CanoaWindowsHost, canoa_providers(host) -> (ExecutorProvider | None, PathProvider | None), open_place(name), forget_hosts()
canoa_sdk.reach.path:    PosixReachPath, WindowsReachPath, path_class(paths), file_stat(data) -> pathapi.FileStat   # a pathapi Path over the reach's file calls
canoa_sdk.reach.process: ReachExecutor, ReachProcess, start_of(command, args, cwd=, env=, stdin=, script_shell=) -> the reach's ExecStart map
canoa_sdk.http:         client(**options) -> pathapi.http.HTTPClient;  syshttp_client(**options) -> syshttp.client.HTTPClient;  fetch(url, method="GET", **options) -> syshttp HTTPResponse
                         PathapiTransport, SyshttpTransport   # send(method, url, *, headers, body=None, timeout, stream=False), close(); built with no arguments
                         use_as_default() -> dict[str, str]   # the variables it set
```

A failure of the reach starts with a word; the exception is `not_found` `FileNotFoundError`, `denied` and `outside_root` `PermissionError`, `exists`
`FileExistsError`, `not_a_directory` `NotADirectoryError`, `is_a_directory` `IsADirectoryError`, `not_empty`, `invalid`, `io` and `crosses_devices`
`OSError` (`ENOTEMPTY`, `EINVAL`, `EIO`, `EXDEV`), `unsupported` `NotImplementedError`, `timeout` `TimeoutError`, `connect`, `proxy`, `route` and `unavailable`
`ConnectionError`, `tls` `ssl.SSLError`, `too_large` `OSError(EFBIG)`. A transport raises only the contract's: `TimeoutError`, `ConnectionError`,
`ssl.SSLError`, `ValueError`, `OSError(EIO|EFBIG)`, with no URL or header value in the text.

## Calling the providers the host has loaded (`canoa_sdk.services`)

```python
providers_of(kind) -> list[Provider]         # every loaded provider serving `kind` (a client class, a kind class or a kind's name), unavailable ones included
service(name, kind=None) -> Client           # the provider an extension declares as `name`, bound as `kind` (the service's own when None); UnknownServiceError (a LookupError) when none does, TypeError when it is another kind
services() -> list[dict]                     # canoa_sdk.services.services(): name, kind, provider, title, extension of each
host().service(name, kind=None); host().services(); host().providers_of(kind)   # the same through hostctl's host (needs the `host` extra); any place's
provider(kind, id) -> Client                 # the loaded provider `id` bound as `kind`; UnknownProviderError (a LookupError) when there is none or it serves another kind; also host().provider(...)
egress(id="") -> Egress                      # `egress.py`, also host().egress(id): one route to send requests by; no id is the call's scope's own, another only when the person shared it with the scope (`[network.routes.ID] share_with`); UnknownEgressError (a LookupError) for one the host will not give, the same as for one it lacks
read_secret(id) -> str                       # `held_secret.py`, also host().secret(id): the value of a secret of the host's store; only the ones the call's own account's settings name (`{secret:ID}`) or the person shared with its scope (`[host.secrets.ID] share_with`); UnknownSecretError (a LookupError) for any other, the same as for one the store lacks; SecretUnavailableError (an OSError with `.locked`) when the store is locked or did not answer. A str cannot be wiped: hold it no longer than needed, never log it
egress.id, .title, .route                    # the route's name and a sentence of where requests leave by
egress.client(**options) / .syshttp_client(**options) / .transport() / .syshttp_transport()   # pathapi's and syshttp's clients and transports, sending by this route alone; .close() lets go before the call ends (it ends with the call anyway)
class Provider: key, kinds, display_name, version, serves(kind), why_not(), available(), client(kind=None) -> Client
class Client(kind=<a kind class>):           # subclass it to write the slots' signatures (the generated `consumers.py` of an extension SDK does)
    remote; has(slot) -> bool; <slot>(*args) # every slot of the kind by name; plain data comes back plain, an object is a Client of its kind
    _default_<slot>(*args)                   # what a slot the provider left unfilled does; Unsupported when not defined
register(*modules_or_classes)                # teaches the two lookups the kinds of a generated `kinds.py` and the clients of a `consumers.py` by kind name; canoa_sdk's own are known
```

They go through `host_reach.services()`/`service(name)` and Guatiao's `guatiao.host` (`providers`, `get`, `bind`), which answers for the host
that loaded the code calling, so call them from a slot, on every call, never at import. A slot whose last argument is the lent `host_reach` is
given the one of the slot running. Each pin a lookup took and each object a call answered with is given back when the slot returns
(`reach.bound(reach)` ends the same way, for a test). `kind` as a string needs the kind class registered: `canoa_sdk.kinds` is, and an
extension's SDK registers its own when it is imported.

## An SDK for an extension's kinds

`tools/write_extension_sdk.py EXTENSION_FOLDER [--check]` writes `bindings/python/<crate>-sdk/src/<crate>_sdk/{kinds,providers,consumers,models}.py`
from `include/<crate>.kinds.json` (and `.schemas.json`) of the extension: the kinds `canoa_sdk.kinds` has are imported, a provider kind gets a
base class (`WithForm, provide.Provider, kinds.K`, its required slots `@abstract`), an object kind a base class whose required slots refuse with
`Unsupported`, every kind a `<K>Client`, every schema a `TypedDict`. `pyproject.toml`, `__init__.py` and `py.typed` are written once and are the
extension's own. Canoa-mail's is `extensions/canoa-mail/bindings/python/canoa-mail-sdk`; `tests/test_extension_sdk.py` holds the generator's
tests and checks that what canoa-mail commits is current.

## Gotchas

- A Python library shares one interpreter with every other: two libraries needing different versions of a package need separate hosts.
- A provider that starts a program does it through the `spawner` its slot is handed, and destroys the spawner it was handed.
- Every work slot of the kinds Canoa defines (not `describe`, and not the objects a provider hands back) is handed one more argument, last: `reach`, a `host_reach` lent for the call (`kinds.HostReach`, annotated `Lent[kinds.HostReach]`). It is the host's, never to be kept past the call. The SDK's base classes declare it (`read(request, spawner, fetch, reach)`, `apply(request, reach)`, `tail(request, reach)`), but a subclass's slot does not have to: when its method takes one argument fewer the SDK keeps the reach as the current one for the call and calls it without, and a method that names it (or takes `*args`) is handed it too. That is how `host()`, `env()` and `canoa_sdk.http` find it; outside a slot call they raise `RuntimeError`.
- `host()`/`env()` hosts, their paths, programs and responses belong to the call that made them: a program the call leaves running is killed with its tree when the call returns, an opened file or a streamed response must be closed in the slot, and using any of them where no slot is running is `RuntimeError`. A thread the provider starts has no reach: ContextVars do not cross to it.
- `host().run(command)` renders a string or a list through the place's shell (`sh` for `paths = "posix"`, PowerShell for `windows`) as hostctl does; a hostctl `Exec(program, *args)` runs a program with no shell. A finalized Windows command line goes to `cmd`.
- `reach.path`'s `write_bytes` is one atomic whole-file write (no parents); `open("wb")` and the other modes are positioned writes to the place's file and are not atomic. `chmod(follow_symlinks=False)` and hard links are `NotImplementedError`; `rename` within a place only (another place is `OSError(EXDEV)`, which `move()` takes as the cue to copy).
- The HTTP transports send `max_redirects = 0`, `decode = false`: pathapi's and syshttp's clients own redirects, decoding, cookies and retries. `PathapiTransport.send(stream=False)` with a body in memory is the reach's `fetch` (a reply over `pathapi.http.MAX_REPLY_BYTES` is `OSError(EFBIG)`); the clients always ask the transport for a stream, so a client's requests go through `begin`. A timeout that is `None` leaves the host's default (10 s to connect, 60 s to read). `verify=False` is not offered: the person's `[network]` decides trust.
- `http.use_as_default()` sets `SYSHTTP_DEFAULT_TRANSPORT` (under the prefix `SYSHTTP_PREFIX` names, as syshttp reads it) and `PATHAPI_HTTP_TRANSPORT=canoa` unless the process sets them; pathapi 0.1.2 resolves its value through the `pathapi.http_transports` entry point, which exists once canoa-sdk is installed (not from a source tree on `sys.path`). Nothing sets them at import.
- `Provider` classes must come before kind protocols in the bases; the SDK's already do, so subclass the SDK's.
- `kinds.SdkProvider`, `kinds.Sdk` and `kinds.LentHttp` (generated from `canoa.sdk_provider.kinds.json`): a vendor's client for an account type. A provider implements `describe` (id, title, the `standards` it serves, the `credential` and `auth` the host writes, its `capabilities`) and `open(request, http)`, which returns an `Sdk` with `models`, `chat`, `embed`, `rerank`, `transcribe`, `speak` and `speak_stream` (a `kinds.AudioStream` whose `next()` answers a `speak_chunk`, with no `audio` at the end, and `stop()`; declared by a `text_to_speech` capability with `stream`); `http.request` takes an `HttpRequest` whose `body` is bytes (`Bytes`, a multipart form built by the provider) and answers an `HttpReply` whose `body` is bytes with its `content_type`; it names only paths to `http.request` and never sees the key. `LentClient(http)` wraps it: `get(path)`, `post_json(path, value)`, `post_bytes(path, content_type, data)`, `post_multipart(path, Multipart)` (each also takes `headers=`, `max_bytes=`, `timeout_secs=`) and `request(method, path, body=...)` answer a `LentReply` (`status`, `body` bytes, `content_type`, `ok`, `text()`, `json()`, `raise_for_status()`), `Multipart(boundary=None).text(name, value).file(name, file_name, content_type, data)` has `content_type` and `finish()`; `stream(method, path, ...)` and `stream_json(path, value)` (same options) answer a `LentStream` once the head has come (`status`, `content_type`, `headers`, `ok` at once; iterating gives the body's bytes a chunk at a time, `read()` the rest, `close()` or leaving `with` stops it; the host's `http.stream` hands out a `kinds.LentBody`, whose `next()` answers a `body_chunk`, with no `data` at the end); `close()` destroys the lent HTTP. No hand-written `Sdk` base beyond the refusals.
