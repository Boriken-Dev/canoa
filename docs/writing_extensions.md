# Writing an extension

This page is the way in for someone who adds to {{ name }}. Each section says what the part is, in a few lines, and points at the page
or the file in the repository that holds the detail and a working example.

## What an extension is

An extension is a **library of providers**. A provider serves one **kind** (a secret provider, a Store type, a speech engine, a mail
backend, a daemon's plan, ...) and a library may serve several. Beside providers, an extension may give the host data and
processes (the next sections). There are two ways to write one, and a library may be either:

| | Rust | Python, JavaScript or TypeScript |
| --- | --- | --- |
| What it is | a crate in `extensions/` with a `library` function | a folder of modules and a `*.guatiao` manifest |
| How the host loads it | `crates/canoa-host/src/bundled.rs` names it in one line, so it ships in the binary | `[host.extensions.NAME]` in {{ config_file }}, or installed from an [extensions catalog](configuration.md#extensions-catalogs) |
| Needs a build | yes | no: JavaScript runs in QuickJS, which the host carries; Python needs the person's Python |
| Example | `extensions/canoa-ntfy`, `extensions/canoa-proxy` | `examples/providers/` |

What decides which libraries load is the person's: an extension cannot enable itself or another one, and the person turns one off with
`[host.disabled]`. The kinds an extension serves are written down in `crates/canoa/AGENTS.md` and, for each language's SDK, in
`bindings/python/canoa-sdk/AGENTS.md` and `bindings/js/canoa-sdk/AGENTS.md`.

## Writing a provider

**Rust.** Implement the kind's trait from `canoa` (one Cargo feature per kind, listed in `crates/canoa/AGENTS.md`), put the provider in
the library, and take the lent `&dyn HostReach` that every slot after `describe` receives. A small complete one is
`extensions/canoa-ntfy` (a `notifier`); `extensions/canoa-mail` is a larger one that also defines kinds of its own.

**Python, JavaScript, TypeScript.** Subclass the SDK's base class for the kind and fill the slots that differ; the SDK reads a
description from a dataclass (Python) or a JSON Schema (JavaScript) to make the settings form. The table of kinds and base classes,
the manifest, TypeScript's rules and how to try a folder are in [Providers written as scripts](script_providers.md); each language's
`examples/providers/*/region` is the shortest working provider and `examples/providers/*/account` a larger one.

## Contributing to the host

A provider of the `extension_contribution` kind says what the extension gives the host besides providers. `Contribution` holds six
things, each of which the person sees, and none of which is written to their {{ config_file }}:

| Field | What it does |
| --- | --- |
| `env` | operations on environment variables of the programs the host starts (set, set if unset, prepend, append, remove), for every program, for agents, or for one harness |
| `defaults` | settings in a layer **below** the person's files: a value they write wins |
| `enforced` | settings in a layer **above** them, shown locked with the extension's name; for what cannot work otherwise |
| `shared` | values kept under `[ext.ID]`, which other extensions and providers read (`host_reach.config("ext.ID.key")`) |
| `services` | named singletons, below |
| `daemons`, `needs` | a process the host keeps, and what must be in place first, below |

The host reads a contribution once the libraries are loaded and again when they, the `[ext.ID]` table, `[host.disabled]`,
`[host.service_providers]` or `[host.env]` change, so a contribution may follow the person's settings (`ContributeRequest.settings` is their `[ext.ID]`). It is data: it starts nothing and
reaches no network. An extension may not set what decides which libraries load (`[host.extensions]`, `[host.providers]`,
`[host.disabled]`); the host drops those and says so in its log. What the person sees, and how a value from an extension shows in
Settings and `{{ program }} check`, is under [What extensions give the host](configuration.md#what-extensions-give-the-host); the
types are in `crates/canoa/AGENTS.md` (`extension_contribution`). `extensions/canoa-proxy` is the worked example.

**Services.** A `ServiceDecl::new(name, kind, provider)` offers one provider of your library, of any kind, to everyone under a name,
made once per host. Another extension or script finds it with `host_reach.service(name)` or, in an SDK, `host().service(name)`. Two
extensions that declare one name: the first loaded is used and the person picks the other with `[host.service_providers]`.

## Running a daemon

Declare a `DaemonDecl` and serve the `host_daemon` kind, which answers the plan (program, arguments, how to know it is ready, what it
publishes). The host starts, watches, restarts and ends the process, and puts in force what it publishes only while it is ready.
[Extensions that run a process](extensions.md) tells all of it, with the local proxy (`extensions/canoa-proxy`) as the example: one
proxy for the host, its endpoint and credential given to every program as variables and to providers under `[ext.proxy]`.

## Declaring what must be in place first

A `Need` (a setting, a secret, a store to unlock, an account to sign in) on the extension or on a daemon keeps what depends on it
stopped and is asked of the person by the first-start screen, the Setup needed page and `{{ program }} setup`, all drawn from the
need's own schema and form: the extension draws no screen. See [What must be in place first](extensions.md#what-must-be-in-place-first-setup).

## Reaching files, programs and the network

A provider has none of these of its own. Every slot after `describe` is lent a **reach** for the call: this computer and each of
`[host.environments]` for files, programs and terminals, and HTTP through the **route** the call's scope selected (the host's, an
account's or a session's), with the proxy and client certificates the person configured. A route that does not open refuses the request;
nothing falls back to a direct one. The host adds no limit on what the person's own account reaches.

| Language | Use |
| --- | --- |
| Python | `host()`, `env(name)`, `http.client()`, `egress(id)` in `canoa_sdk` (extras `host` and `http`) |
| JavaScript, TypeScript | `host()`, `env(name)`, `http`, `fetch`, `host().egress(id)`, synchronous, nothing to install |
| Rust | the `&dyn HostReach` argument: `spawn`, `read_file`, `fetch(HttpRequest)`, `egress(id)`, `config_as::<T>(path)` |

The calls are in [Files, programs and the network from Python](script_providers.md#files-programs-and-the-network-from-python)
and [from JavaScript](script_providers.md#files-programs-and-the-network-from-javascript); `examples/providers/*/reach` reads a
file of the session's environment and falls back to an address. A provider that must send by one route in particular asks for an
**egress**, and gets another route than its own only when that route's table says `share_with` it
([Asking for a route](script_providers.md#asking-for-a-route-an-egress), [the network](configuration.md#the-network)).

## Calling other providers

A slot may call the providers the host has loaded, in any language: `providers_of(Client)` lists them and `service(name, Client)`
(`host().service(name)` in JavaScript) takes the one an extension declared. A provider is called as its kind says, whichever library
serves it. See [Calling the providers the host has loaded](script_providers.md#calling-the-providers-the-host-has-loaded-and-an-extensions-own-sdk);
`examples/providers/*/mail_consumer` calls the mail backends.

## An SDK for the kinds you define

`canoa_sdk` carries the kinds {{ name }} comes with. An extension that defines kinds of its own commits their description
(`include/<crate>.kinds.json`, written by a test of the crate) and generates an SDK for each language on top of `canoa_sdk` with
`tools/write_extension_sdk.py` and `tools/write_extension_sdk.mjs` (`--check` says whether it is current): base classes to implement,
clients to call, and the models. `extensions/canoa-mail` is the example, with `examples/providers/*/mail_backend` as a provider
written against it; the commands and the layout are under
[Calling the providers the host has loaded, and an extension's own SDK](script_providers.md#calling-the-providers-the-host-has-loaded-and-an-extensions-own-sdk).

## Checklist

1. A crate or a folder, one provider per kind, each with a `describe` that answers the same every time.
2. Settings read into a typed struct (Rust) or a dataclass or schema (scripts), never by hand from JSON.
3. Files, programs and network only through the reach.
4. A contribution only for what the person should not have to write; anything that blocks a start is a `Need`.
5. A test that loads the library through the host: `crates/canoa-host/tests/script_providers.rs` does it for the examples.
6. A shipped `AGENTS.md` beside the README that states the library's public API.
